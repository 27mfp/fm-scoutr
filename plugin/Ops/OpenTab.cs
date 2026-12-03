using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using SI.Bindable;
using UnityEngine.AddressableAssets;
using UnityEngine.ResourceManagement.AsyncOperations;
using SI.Core;
using UnityEngine;

namespace FmAgent;

/// <summary>
/// The bridge's <c>open_tab</c> op: open a game-world main tab through the game's own
/// <c>FM.UI.OpenPrimaryTabEvent</c>, the event that carries a <c>PanelID</c> to the tab handler.
///
/// The panel is one of the <c>SI.Bindable.PanelID</c> assets the game has loaded, named by its
/// asset name or its numeric id. Without a panel, or with one that matches nothing, the op sends
/// nothing and lists the loaded panels (filtered by the given text), so the name is read from the
/// game rather than guessed. The reply reports dispatch only; a screen's own read (for example
/// <c>lineup_read</c>) confirms what opened.
/// </summary>
internal static class OpenTab
{
    private const int MaxListed = 400;

    public static object Run(string panel, bool secondary = false, string assetGuid = null)
    {
        var loaded = Resources.FindObjectsOfTypeAll<SI.Bindable.PanelID>()
            .Where(id => id != null)
            .Select(id => (Id: id, Name: Safe(() => id.name), Number: Safe(() => id.ID)))
            .ToList();

        var wanted = panel?.Trim();
        if (!string.IsNullOrEmpty(wanted))
        {
            var matches = loaded.Where(entry =>
                    string.Equals(entry.Name, wanted, StringComparison.OrdinalIgnoreCase) ||
                    entry.Number.ToString() == wanted)
                .ToList();
            if (matches.Count == 1)
            {
                return Send(matches[0].Id, matches[0].Name, matches[0].Number, secondary);
            }
            if (matches.Count > 1)
            {
                throw new InvalidOperationException(
                    "the panel '" + wanted + "' matches " + matches.Count + " loaded PanelID assets; name it by id: " +
                    string.Join(", ", matches.Select(entry => entry.Name + "=" + entry.Number)));
            }
        }

        if (secondary && assetGuid != null)
        {
            return LoadSecondary(wanted, assetGuid);
        }

        var filter = wanted ?? string.Empty;
        var listed = loaded
            .Where(entry => filter.Length == 0 ||
                            (entry.Name?.IndexOf(filter, StringComparison.OrdinalIgnoreCase) ?? -1) >= 0)
            .OrderBy(entry => entry.Name, StringComparer.OrdinalIgnoreCase)
            .Take(MaxListed)
            .Select(entry => (object)new Dictionary<string, object> { ["name"] = entry.Name, ["id"] = entry.Number })
            .ToList();
        return new Dictionary<string, object>
        {
            ["dispatched"] = false,
            ["loaded"] = loaded.Count,
            ["panels"] = listed,
            ["note"] = string.IsNullOrEmpty(wanted)
                ? "no panel was named, so nothing was sent; these are the loaded PanelID assets"
                : "no loaded PanelID is named '" + wanted + "' exactly, so nothing was sent; these contain it",
        };
    }

    private const int AssetTimeoutMs = 8000;
    private static AssetRequest _pending;
    private static AssetReferenceT<PanelID> _retained;
    private static long _retainUntil;

    private sealed class AssetRequest
    {
        public string Name;
        public long Deadline;
        public AssetReferenceT<PanelID> Asset;
        public AsyncOperationHandle<PanelID> Handle;
        public TaskCompletionSource<object> Completion = new(TaskCreationOptions.RunContinuationsAsynchronously);
    }

    private static Task<object> LoadSecondary(string name, string guid)
    {
        if (string.IsNullOrEmpty(name) || !Guid.TryParseExact(guid, "N", out _))
        {
            throw new ArgumentException("a secondary tab asset requires a panel name and asset GUID");
        }
        if (_pending != null || _retained != null)
        {
            throw new InvalidOperationException("another secondary tab asset is still in use");
        }
        var asset = new AssetReferenceT<PanelID>(guid);
        _pending = new AssetRequest
        {
            Name = name,
            Deadline = Environment.TickCount64 + AssetTimeoutMs,
            Asset = asset,
            Handle = asset.LoadAssetAsync(),
        };
        return _pending.Completion.Task;
    }

    public static void Tick()
    {
        if (_retained != null && Environment.TickCount64 >= _retainUntil)
        {
            var asset = _retained;
            _retained = null;
            asset.ReleaseAsset();
        }
        var pending = _pending;
        if (pending == null) return;
        try
        {
            if (!pending.Handle.IsDone && Environment.TickCount64 < pending.Deadline) return;
            _pending = null;
            var id = pending.Handle.IsDone ? pending.Handle.Result : null;
            if (id == null || !string.Equals(id.name, pending.Name, StringComparison.Ordinal))
            {
                pending.Completion.TrySetResult(new Dictionary<string, object>
                {
                    ["dispatched"] = false,
                    ["note"] = "the addressable did not load the expected PanelID",
                });
                return;
            }
            // Let the game take its own reference as it opens the tab over subsequent frames.
            _retained = pending.Asset;
            _retainUntil = Environment.TickCount64 + AssetTimeoutMs;
            pending.Completion.TrySetResult(Send(id, id.name, id.ID, secondary: true));
        }
        catch (Exception error)
        {
            _pending = null;
            pending.Completion.TrySetException(error);
        }
        finally
        {
            if (_pending == null && _retained != pending.Asset)
            {
                pending.Asset.ReleaseAsset();
            }
        }
    }

    private static object Send(SI.Bindable.PanelID id, string name, uint number, bool secondary)
    {
        var events = GameSubsystems.Get<EventSubsystem>();
        if (events == null)
        {
            throw new InvalidOperationException("the game's event subsystem is unavailable");
        }
        EventBase evt;
        string eventName;
        if (secondary)
        {
            var tab = EventBase<FM.UI.SelectSubtabEvent>.GetPooled()
                ?? throw new InvalidOperationException("the game's SelectSubtabEvent pool returned nothing");
            tab.SubtabPanelID = id;
            tab.ObjectUniqueID = -1;
            tab.SecondaryTab = true;
            evt = tab;
            eventName = "FM.UI.SelectSubtabEvent";
        }
        else
        {
            var tab = EventBase<FM.UI.OpenPrimaryTabEvent>.GetPooled()
                ?? throw new InvalidOperationException("the game's OpenPrimaryTabEvent pool returned nothing");
            tab.MainTabPanelID = id;
            evt = tab;
            eventName = "FM.UI.OpenPrimaryTabEvent";
        }
        try
        {
            events.SendEvent(evt);
        }
        catch (Exception error)
        {
            throw new InvalidOperationException("the " + eventName + " dispatch failed: " + Plugin.Describe(error));
        }
        return new Dictionary<string, object>
        {
            ["dispatched"] = true,
            ["event"] = eventName,
            ["panel"] = name,
            ["id"] = number,
            ["note"] = "the tab handler opens the panel over the next frames; read the screen to confirm it",
        };
    }

    private static T Safe<T>(Func<T> read)
    {
        try { return read(); } catch { return default; }
    }
}
