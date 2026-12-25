using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading;
using System.Threading.Tasks;
using BepInEx.Logging;

namespace FmAgent;

/// <summary>
/// Loopback line protocol: one compact JSON object per line. Only one client is served
/// at a time. Requests are handed to the main-thread queue and answered after Update runs
/// them, or with a timeout error after 20 seconds.
/// </summary>
internal sealed class TcpBridge
{
    public const int DefaultPort = 27127;
    private static readonly TimeSpan ReplyTimeout = TimeSpan.FromSeconds(20);

    private readonly ManualLogSource _log;
    private readonly object _clientGate = new();
    private TcpListener _listener;
    private Thread _acceptThread;
    private TcpClient _client;
    private volatile bool _stopping;

    public int Port { get; }

    public TcpBridge(ManualLogSource log)
    {
        _log = log;
        Port = ReadPort(log);
    }

    private static int ReadPort(ManualLogSource log)
    {
        var raw = Environment.GetEnvironmentVariable("FM_BRIDGE_PORT");
        if (string.IsNullOrWhiteSpace(raw))
        {
            return DefaultPort;
        }

        if (int.TryParse(raw.Trim(), out var port) && port > 0 && port < 65536)
        {
            return port;
        }

        log.LogWarning($"[FmAgent] ignoring invalid FM_BRIDGE_PORT='{raw}' (expected 1-65535)");
        return DefaultPort;
    }

    public void Start()
    {
        try
        {
            _listener = new TcpListener(IPAddress.Loopback, Port);
            _listener.Start();
            _acceptThread = new Thread(AcceptLoop)
            {
                IsBackground = true,
                Name = "FmAgent-Tcp",
            };
            _acceptThread.Start();
            _log.LogInfo($"[FmAgent] TCP bridge listening on 127.0.0.1:{Port}");
        }
        catch (Exception ex)
        {
            _listener = null;
            _log.LogError($"[FmAgent] TCP bridge could not listen on 127.0.0.1:{Port}: {Plugin.Describe(ex)}");
        }
    }

    public void Stop()
    {
        _stopping = true;
        try
        {
            _listener?.Stop();
        }
        catch
        {
            // already stopped
        }

        lock (_clientGate)
        {
            try
            {
                _client?.Close();
            }
            catch
            {
                // already closed
            }
            _client = null;
        }

        try
        {
            _acceptThread?.Join(2000);
        }
        catch
        {
            // best effort
        }
    }

    private void AcceptLoop()
    {
        while (!_stopping)
        {
            TcpClient client;
            try
            {
                client = _listener.AcceptTcpClient();
            }
            catch (SocketException)
            {
                if (_stopping)
                {
                    break;
                }
                Thread.Sleep(100);
                continue;
            }
            catch (ObjectDisposedException)
            {
                break;
            }
            catch (Exception ex)
            {
                _log.LogError("[FmAgent] accept failed: " + Plugin.Describe(ex));
                Thread.Sleep(100);
                continue;
            }

            lock (_clientGate)
            {
                _client = client;
            }

            try
            {
                HandleClient(client);
            }
            catch (Exception ex)
            {
                _log.LogError("[FmAgent] connection failed: " + Plugin.Describe(ex));
            }
            finally
            {
                lock (_clientGate)
                {
                    _client = null;
                }
                try
                {
                    client.Close();
                }
                catch
                {
                    // already closed
                }
            }
        }
    }

    private void HandleClient(TcpClient client)
    {
        client.NoDelay = true;
        client.ReceiveTimeout = 120000;

        var encoding = new UTF8Encoding(false);
        using var stream = client.GetStream();
        using var reader = new StreamReader(stream, encoding, false, 8192, true);
        using var writer = new StreamWriter(stream, encoding, 8192, true)
        {
            NewLine = "\n",
            AutoFlush = true,
        };

        while (!_stopping)
        {
            string line;
            try
            {
                line = reader.ReadLine();
            }
            catch (IOException)
            {
                break;
            }
            catch (ObjectDisposedException)
            {
                break;
            }

            if (line == null)
            {
                break;
            }
            if (line.Length == 0)
            {
                continue;
            }

            var response = Dispatch(line);
            try
            {
                writer.WriteLine(JsonSerializer.Serialize(response));
            }
            catch (IOException)
            {
                break;
            }
            catch (ObjectDisposedException)
            {
                break;
            }
            catch (Exception ex)
            {
                _log.LogError("[FmAgent] write failed: " + Plugin.Describe(ex));
                break;
            }
        }
    }

    private Dictionary<string, object> Dispatch(string line)
    {
        var id = 0;
        try
        {
            var request = Request.Parse(line);
            id = request.Id;

            var pending = new PendingRequest();
            if (!MainThread.TryEnqueue(() =>
                {
                    try
                    {
                        pending.Complete(Ops.Execute(request));
                    }
                    catch (Exception ex)
                    {
                        pending.Fail(Plugin.Describe(ex));
                    }
                }))
            {
                return Error(id, "request queue is full");
            }

            if (!pending.Done.Wait(ReplyTimeout))
            {
                return Error(id, "the game did not run the request in time");
            }

            if (pending.Error != null)
            {
                return Error(id, pending.Error);
            }

            // The inbox reader spans frames: the main thread starts it and returns a task that
            // later Update ticks complete. Keep this socket thread waiting meanwhile.
            if (pending.Result is Task<object> deferred)
            {
                try
                {
                    if (!deferred.Wait(ReplyTimeout))
                    {
                        return Error(id, "the game did not finish the request in time");
                    }
                    return Ok(id, deferred.Result);
                }
                catch (AggregateException ex)
                {
                    return Error(id, Plugin.Describe(ex));
                }
            }

            return Ok(id, pending.Result);
        }
        catch (Exception ex)
        {
            return Error(id, Plugin.Describe(ex));
        }
    }

    private static Dictionary<string, object> Ok(int id, object result) =>
        new()
        {
            ["id"] = id,
            ["ok"] = true,
            ["result"] = result,
        };

    private static Dictionary<string, object> Error(int id, string error) =>
        new()
        {
            ["id"] = id,
            ["ok"] = false,
            ["error"] = error ?? "unknown error",
        };

    private sealed class PendingRequest
    {
        public readonly ManualResetEventSlim Done = new(false);
        public object Result;
        public string Error;
        private int _completed;

        public void Complete(object result)
        {
            if (Interlocked.Exchange(ref _completed, 1) == 0)
            {
                Result = result;
                Done.Set();
            }
        }

        public void Fail(string error)
        {
            if (Interlocked.Exchange(ref _completed, 1) == 0)
            {
                Error = error;
                Done.Set();
            }
        }
    }
}

internal sealed class Request
{
    public int Id;
    public string Op;
    public string Raw;
    public bool Sender;
    public bool Detail;
    public bool Chain;
    public bool Confirm;
    public string MessageId;
    public string MarkAction;
    public bool AcceptConfirmation;
    public int Index;
    public int OptionIndex;
    public int Times = 1;
    public bool StopOnMatchDay = true;
    public string TypeName;
    public string Panel;
    public string AssetGuid;
    public int? ObjectId;
    public string Experiment;
    public string Filter;
    public readonly List<string> Properties = new();
    public string Formation;
    public string Mentality;
    public string PressingIntensity;
    public string PassingDirectness;
    public string Tempo;

    /// <summary>A string property, or null when it is absent or not a string.</summary>
    private static string Text(JsonElement root, string key) =>
        root.TryGetProperty(key, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() : null;

    public static Request Parse(string line)
    {
        JsonDocument document;
        try
        {
            document = JsonDocument.Parse(line);
        }
        catch (JsonException ex)
        {
            throw new FormatException("invalid json: " + ex.Message);
        }

        using (document)
        {
            var root = document.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                throw new FormatException("request must be a JSON object");
            }

            var request = new Request { Raw = line };
            if (!root.TryGetProperty("id", out var idElement) || !idElement.TryGetInt32(out request.Id))
            {
                throw new FormatException("missing or invalid integer 'id'");
            }
            if (!root.TryGetProperty("op", out var opElement) || opElement.ValueKind != JsonValueKind.String)
            {
                throw new FormatException("missing or invalid string 'op'");
            }

            request.Op = opElement.GetString();
            // Optional inbox flags: only a JSON true enables the extra work.
            request.Sender = root.TryGetProperty("sender", out var sender) && sender.ValueKind == JsonValueKind.True;
            request.Detail = root.TryGetProperty("detail", out var detail) && detail.ValueKind == JsonValueKind.True;
            request.Chain = root.TryGetProperty("chain", out var chain) && chain.ValueKind == JsonValueKind.True;
            request.Confirm = root.TryGetProperty("confirm", out var confirm) && confirm.ValueKind == JsonValueKind.True;
            request.AcceptConfirmation = root.TryGetProperty("accept_confirmation", out var acceptConfirmation) && acceptConfirmation.ValueKind == JsonValueKind.True;
            if (root.TryGetProperty("index", out var index) && index.ValueKind == JsonValueKind.Number)
            {
                request.Index = index.GetInt32();
            }
            if (root.TryGetProperty("option_index", out var optionIndex) && optionIndex.ValueKind == JsonValueKind.Number)
            {
                request.OptionIndex = optionIndex.GetInt32();
            }
            if (root.TryGetProperty("times", out var times) && times.ValueKind == JsonValueKind.Number
                && times.TryGetInt32(out var parsedTimes))
            {
                request.Times = Math.Clamp(parsedTimes, 1, 20);
            }
            // Explicitly false disables; the schema's default (true) stands otherwise.
            request.StopOnMatchDay = !(root.TryGetProperty("stop_on_match_day", out var stopOnMatchDay)
                && stopOnMatchDay.ValueKind == JsonValueKind.False);
            if (root.TryGetProperty("type", out var typeName) && typeName.ValueKind == JsonValueKind.String)
            {
                request.TypeName = typeName.GetString();
            }
            if (root.TryGetProperty("properties", out var properties) && properties.ValueKind == JsonValueKind.Array)
            {
                foreach (var property in properties.EnumerateArray())
                {
                    if (property.ValueKind == JsonValueKind.String)
                    {
                        request.Properties.Add(property.GetString());
                    }
                }
            }
            request.MessageId = Text(root, "message_id");
            request.MarkAction = Text(root, "action");
            request.Formation = Text(root, "formation");
            request.Mentality = Text(root, "mentality");
            request.PressingIntensity = Text(root, "pressing_intensity");
            request.PassingDirectness = Text(root, "passing_directness");
            request.Tempo = Text(root, "tempo");
            request.Panel = Text(root, "panel");
            request.AssetGuid = Text(root, "asset_guid");
            if (root.TryGetProperty("object_id", out var objectId) && objectId.ValueKind == JsonValueKind.Number
                && objectId.TryGetInt32(out var parsedObjectId))
            {
                request.ObjectId = parsedObjectId;
            }
            request.Experiment = Text(root, "experiment");
            request.Filter = Text(root, "filter");
            return request;
        }
    }
}

/// <summary>Request handlers. Always invoked on the game's main thread.</summary>
internal static class Ops
{
    public static object Execute(Request request)
    {
        switch (request.Op)
        {
            case "ping":
                return Ping();
            case "whoami":
                return WhoAmI();
            case "dump_ui":
                return UiDump.Capture(request.Raw);
            case "probe_ui":
                return Probe.Capture();
            case "inbox_list":
                return Inbox.BeginList(request.Sender, request.Detail);
            case "inbox_options":
                if (!request.Chain)
                {
                    throw new InvalidOperationException("inbox_options needs chain=true: walking the news response chain is still experimental");
                }
                return Inbox.BeginOptions(request.Index);
            case "inbox_mark":
                if (!request.Confirm)
                    throw new InvalidOperationException("inbox_mark needs confirm=true");
                return Inbox.BeginMark(request.MessageId, request.MarkAction);
            case "inbox_respond":
                if (!request.Confirm)
                {
                    throw new InvalidOperationException("inbox_respond needs confirm=true: it sends a news reply to the game");
                }
                return Inbox.BeginRespond(request.Index, request.OptionIndex, request.AcceptConfirmation);
            case "inbox_fields":
                return Inbox.BeginFields(request.Index);
            case "continue_game":
                if (!request.StopOnMatchDay)
                {
                    throw new InvalidOperationException(
                        "continue_game refuses stop_on_match_day=false: continuing past a match day (instant result, confirm team selection) is a different surface and is not wired yet");
                }
                return Continue.Begin(request.Times);
            case "reference_fields":
                return ReferenceFields.Capture(request.TypeName);
            case "bound_reference_fields":
                return ReferenceFields.CaptureBound(request.Raw);
            case "list_subtabs":
                return SubtabsDiscovery.Capture(request.Raw);
            case "board_requests":
                return Inbox.BeginBoard();
            case "staff_adverts_list":
                return Inbox.BeginStaffAdvertsList();
            case "work_permit_read":
                return Inbox.BeginWorkPermitRead();
            case "club_values":
                return Inbox.BeginValues(request.Properties);
            case "load_last_save":
                return LoadCareer.Begin(null);
            case "load_experiment_save":
                return LoadCareer.Begin(request.Experiment
                    ?? throw new InvalidOperationException("load_experiment_save requires an experiment name"));
            case "save_game":
                return SaveGame.Run();
            case "tactics_set":
                return Inbox.BeginTactics(request.Formation, request.Mentality, request.PressingIntensity,
                    request.PassingDirectness, request.Tempo);
            case "squad_read":
                return SquadRead.Run(request.Filter);
            case "send_event":
                return SendEvent.Run(request.Raw);
            case "binding_value":
                return BindingValue.Run(request.Raw);
            case "ui_find":
            case "ui_press":
            case "ui_press_copy_tactic_source":
            case "ui_hover":
            case "ui_pointer":
            case "ui_set_value":
            case "ui_bindings":
                return UiControl.Run(request.Op, request.Raw);
            case "newgen_evidence":
                return NewGenEvidence.Run(request.Raw);
            case "newgen_flags":
                return Inbox.BeginNewGenFlags(request.Raw);
            case "game_state":
                return GameState.Capture();
            case "open_tab":
                return OpenTab.Run(request.Panel);
            case "open_secondary_tab":
                return OpenTab.Run(request.Panel, secondary: true, assetGuid: request.AssetGuid,
                    explicitObjectId: request.ObjectId);
            case "open_bound_secondary_tab":
                return OpenTab.Run(request.Panel, secondary: true, assetGuid: request.AssetGuid,
                    useTabObject: true, explicitObjectId: request.ObjectId);
            case "lineup_read":
                return Inbox.BeginLineup();
            case "event_log_start":
                return EventLog.Start(request.Raw);
            case "event_log_read":
                return EventLog.Read();
            case "event_log_stop":
                return EventLog.Stop();
            case "interop_event_ids":
                return InteropEventIds.Run(request.Raw);
            case "translations":
                return Translations.Run(request.Raw);
            case "echo":
                return Echo(request);
            default:
                throw new NotSupportedException("unknown op '" + request.Op + "'");
        }
    }

    private static object Ping() =>
        new Dictionary<string, object>
        {
            ["agent"] = "fmagent-bepinex",
            ["pid"] = Environment.ProcessId,
            ["on_main_thread"] = Plugin.IsMainThread,
            ["unity_version"] = RuntimeTypes.UnityVersion(),
        };

    private static object WhoAmI() =>
        new Dictionary<string, object>
        {
            ["pid"] = Environment.ProcessId,
            ["thread_id"] = Environment.CurrentManagedThreadId,
            ["on_main_thread"] = Plugin.IsMainThread,
        };

    private static object Echo(Request request)
    {
        if (JsonNode.Parse(request.Raw) is not JsonObject copy)
        {
            throw new FormatException("request must be a JSON object");
        }
        copy.Remove("op");
        return copy;
    }
}
