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

    public static object Run(string panel, bool secondary = false, string assetGuid = null, bool useTabObject = false, int? explicitObjectId = null)
    {
        var objectId = -1;
        if (secondary && explicitObjectId.HasValue)
        {
            if (explicitObjectId.Value < 0)
            {
                throw new ArgumentException("object_id must be non-negative");
            }
            objectId = explicitObjectId.Value;
        }
        else if (secondary && useTabObject)
        {
            var resolved = ObjectIdOf(assetGuid);
            if (!resolved.HasValue)
            {
                return new Dictionary<string, object>
                {
                    ["dispatched"] = false,
                    ["note"] = "the current tab list has no unique object for the panel asset",
                };
            }
            objectId = resolved.Value;
        }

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
                return Send(matches[0].Id, matches[0].Name, matches[0].Number, secondary, objectId);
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
            return LoadSecondary(wanted, assetGuid, objectId);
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

    private static int? ObjectIdOf(string guid)
    {
        if (!Guid.TryParseExact(guid, "N", out _)) return null;

        var ids = new HashSet<int>();
        foreach (var module in Resources.FindObjectsOfTypeAll<GameWorldTabsAndBookmarksModule>())
        {
            if (module == null) continue;
            var rows = module.m_currentSubtabsList?.m_builtSubmenus;
            if (rows == null) continue;
            for (var index = 0; index < Math.Min(rows.Count, 100); index++)
            {
                var row = rows[index];
                ReadTabObject(row, guid, ids);
                var children = row?.ChildList;
                if (children == null) continue;
                for (var child = 0; child < Math.Min(children.Count, 100); child++)
                {
                    ReadTabObject(children[child], guid, ids);
                }
            }
        }
        return ids.Count == 1 ? ids.Single() : null;
    }

    private static void ReadTabObject(SIDropdownElement<PanelSubtabInfo> row, string guid, HashSet<int> ids)
    {
        if (row == null || row.Disable) return;
        var tab = row.PropertyValue;
        if (tab == null || !tab.IsObjectUniqueIDResolved() ||
            !string.Equals(tab.PanelIDRef?.AssetGUID, guid, StringComparison.OrdinalIgnoreCase)) return;
        var id = tab.ObjectUniqueID;
        if (id >= 0) ids.Add(id);
    }

    private const int AssetTimeoutMs = 8000;
    private const int MaxRetainedAssets = 8;
    private static AssetRequest _pending;
    private static readonly List<(AssetReferenceT<PanelID> Asset, long Until)> RetainedAssets = new();

    private sealed class AssetRequest
    {
        public string Name;
        public int ObjectId;
        public long Deadline;
        public AssetReferenceT<PanelID> Asset;
        public AsyncOperationHandle<PanelID> Handle;
        public TaskCompletionSource<object> Completion = new(TaskCreationOptions.RunContinuationsAsynchronously);
    }

    private static Task<object> LoadSecondary(string name, string guid, int objectId)
    {
        if (!Guid.TryParseExact(guid, "N", out _))
        {
            throw new ArgumentException("a secondary tab asset requires a valid 32-char asset GUID");
        }
        if (_pending != null || RetainedAssets.Count >= MaxRetainedAssets)
        {
            throw new InvalidOperationException("secondary tab asset loads are busy");
        }
        var asset = new AssetReferenceT<PanelID>(guid);
        _pending = new AssetRequest
        {
            Name = name,
            ObjectId = objectId,
            Deadline = Environment.TickCount64 + AssetTimeoutMs,
            Asset = asset,
            Handle = asset.LoadAssetAsync(),
        };
        return _pending.Completion.Task;
    }

    public static void Tick()
    {
        var now = Environment.TickCount64;
        for (var index = RetainedAssets.Count - 1; index >= 0; index--)
        {
            var (asset, until) = RetainedAssets[index];
            if (now < until) continue;
            RetainedAssets.RemoveAt(index);
            asset.ReleaseAsset();
        }
        var pending = _pending;
        if (pending == null) return;
        var retained = false;
        try
        {
            if (!pending.Handle.IsDone && now < pending.Deadline) return;
            _pending = null;
            var id = pending.Handle.IsDone ? pending.Handle.Result : null;
            if (id == null || (!string.IsNullOrEmpty(pending.Name) && !string.Equals(id.name, pending.Name, StringComparison.Ordinal)))
            {
                pending.Completion.TrySetResult(new Dictionary<string, object>
                {
                    ["dispatched"] = false,
                    ["note"] = "the addressable did not load the expected PanelID",
                });
                return;
            }
            // Let the game take its own reference as it opens the tab over subsequent frames.
            RetainedAssets.Add((pending.Asset, now + AssetTimeoutMs));
            retained = true;
            pending.Completion.TrySetResult(Send(id, id.name, id.ID, secondary: true, objectId: pending.ObjectId));
        }
        catch (Exception error)
        {
            _pending = null;
            pending.Completion.TrySetException(error);
        }
        finally
        {
            if (_pending == null && !retained)
            {
                pending.Asset.ReleaseAsset();
            }
        }
    }

    private static object Send(SI.Bindable.PanelID id, string name, uint number, bool secondary, int objectId)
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
            tab.ObjectUniqueID = objectId;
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
            ["object_id"] = secondary ? objectId : null,
            ["note"] = "the tab handler opens the panel over the next frames; read the screen to confirm it",
        };
    }

    private static T Safe<T>(Func<T> read)
    {
        try { return read(); } catch { return default; }
    }
}
