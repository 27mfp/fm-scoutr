using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.Translation;
using UnityEngine;
using UnityEngine.AddressableAssets;

namespace FmAgent;

/// <summary>
/// The bridge's read-only <c>list_subtabs</c> op: enumerates loaded <see cref="PanelID"/> assets,
/// the active screen's secondary tabs, <see cref="MainTabToSubtabsMap"/> navigation groups,
/// <see cref="EntityReferenceToSubtabsMap"/> entity subtab groups, and <see cref="BookmarksList"/>
/// entries directly from live game modules on the main thread.
///
/// Strictly read-only: never loads addressables, opens channels or dispatches events. Missing or
/// renamed fields on older builds are reported in <c>diagnostics</c> with partial results intact.
/// </summary>
internal static class SubtabsDiscovery
{
    private const int MaxDiagnostics = 32;
    private const int MaxRowsPerList = 200;

    public static object Capture(string raw)
    {
        var options = DiscoveryOptions.Subtabs.Parse(raw);
        var missing = new List<string>();
        var errors = new List<string>();
        var mapsFound = new List<string>();

        // 1. Index loaded PanelIDs and open-panel status so every GUID / UID resolves cleanly
        //    without triggering async addressable loads.
        var manager = Safe(() => PanelManager.Exists() ? PanelManager.Instance : null);
        var panelNameByUid = new Dictionary<uint, string>();
        var panelNameByGuid = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var guidByPanelUid = new Dictionary<uint, string>();
        var panelEntries = new List<Dictionary<string, object>>();

        var loadedPanels = Safe(() => Resources.FindObjectsOfTypeAll<PanelID>());
        if (loadedPanels == null)
        {
            NoteMissing(missing, "Resources.FindObjectsOfTypeAll<SI.Bindable.PanelID>");
        }
        else
        {
            var seenPanelPtrs = new HashSet<IntPtr>();
            foreach (var pid in loadedPanels)
            {
                if (pid == null || !seenPanelPtrs.Add(pid.Pointer)) continue;
                var name = Safe(() => pid.name);
                var uid = Safe(() => pid.ID);
                string guid = null;
                if (manager != null)
                {
                    try
                    {
                        if (manager.TryGetPanelIDReference(pid, out var assetRef) && assetRef != null)
                        {
                            guid = Safe(() => assetRef.AssetGUID);
                        }
                    }
                    catch { }
                }
                if (uid != 0 && !string.IsNullOrEmpty(name))
                {
                    panelNameByUid.TryAdd(uid, name);
                }
                if (!string.IsNullOrEmpty(guid) && !string.IsNullOrEmpty(name))
                {
                    panelNameByGuid.TryAdd(guid, name);
                    if (uid != 0) guidByPanelUid.TryAdd(uid, guid);
                }

                if (options.Includes("panels"))
                {
                    var (title, titleId) = SafeTranslate(Safe(() => pid.Title));
                    var isOpen = manager != null && Safe(() => manager.IsOpen(uid));
                    if (DiscoveryOptions.MatchesAny(options.Filter, name, title, guid))
                    {
                        var row = new Dictionary<string, object>
                        {
                            ["name"] = name,
                            ["id"] = uid,
                            ["asset_guid"] = string.IsNullOrEmpty(guid) ? null : guid,
                            ["open"] = isOpen,
                        };
                        if (!string.IsNullOrEmpty(title)) row["label"] = title;
                        if (titleId > 0) row["translation_id"] = titleId;
                        panelEntries.Add(row);
                    }
                }
            }
        }

        string ResolvePanelName(AssetReference assetRef, uint panelUid)
        {
            var assetName = Safe(() => assetRef?.Asset?.name);
            if (!string.IsNullOrEmpty(assetName)) return assetName;

            if (manager != null && assetRef != null)
            {
                var typed = Safe(() => assetRef.TryCast<AssetReferenceT<PanelID>>());
                if (typed != null)
                {
                    try
                    {
                        if (manager.TryGetPanelID(typed, out var resolved) && resolved != null)
                        {
                            var rn = Safe(() => resolved.name);
                            if (!string.IsNullOrEmpty(rn)) return rn;
                        }
                    }
                    catch { }
                }
            }

            if (panelUid != 0 && panelNameByUid.TryGetValue(panelUid, out var byUid))
            {
                return byUid;
            }
            var guid = Safe(() => assetRef?.AssetGUID);
            if (!string.IsNullOrEmpty(guid) && panelNameByGuid.TryGetValue(guid, out var byGuid))
            {
                return byGuid;
            }
            var sub = Safe(() => assetRef?.SubObjectName);
            return string.IsNullOrEmpty(sub) ? null : sub;
        }

        // 2. Locate live GameWorldTabsAndBookmarksModule instance(s).
        var modules = Safe(() => Resources.FindObjectsOfTypeAll<GameWorldTabsAndBookmarksModule>());
        var moduleList = new List<GameWorldTabsAndBookmarksModule>();
        if (modules == null)
        {
            NoteMissing(missing, "GameWorldTabsAndBookmarksModule");
        }
        else
        {
            var seenModules = new HashSet<IntPtr>();
            foreach (var m in modules)
            {
                if (m != null && seenModules.Add(m.Pointer)) moduleList.Add(m);
            }
            if (moduleList.Count == 0)
            {
                NoteMissing(missing, "GameWorldTabsAndBookmarksModule (no live instance)");
            }
        }

        var current = new Dictionary<string, object>();
        var secondaryTabs = new List<Dictionary<string, object>>();
        var mainTabs = new List<Dictionary<string, object>>();
        var entitySubtabs = new List<Dictionary<string, object>>();
        var bookmarks = new List<Dictionary<string, object>>();

        var seenMainMaps = new HashSet<IntPtr>();
        var seenEntityMaps = new HashSet<IntPtr>();
        var seenBookmarkLists = new HashSet<IntPtr>();
        var namedMainMaps = new List<(string Label, MainTabToSubtabsMap Map)>();
        var namedEntityMaps = new List<(string Label, EntityReferenceToSubtabsMap Map)>();
        var namedBookmarkLists = new List<(string Label, BookmarksList List)>();

        foreach (var module in moduleList)
        {
            if (!current.TryGetValue("main_tab", out var mt) || mt == null)
            {
                current["main_tab"] = DescribePanelId(ReadNotifyPanelId(module, "m_currentMainTab", missing, errors), guidByPanelUid);
            }
            if (!current.TryGetValue("secondary_tab", out var st) || st == null)
            {
                current["secondary_tab"] = DescribePanelId(ReadNotifyPanelId(module, "m_currentSecondaryTab", missing, errors), guidByPanelUid);
            }
            if (!current.TryGetValue("open_panel", out var op) || op == null)
            {
                current["open_panel"] = DescribePanelId(ReadNotifyPanelId(module, "m_currentOpenPanel", missing, errors), guidByPanelUid);
            }

            if (options.Includes("current"))
            {
                var currentList = ReadMember<PanelSubtabsList>(module, "m_currentSubtabsList", missing, errors);
                if (currentList != null)
                {
                    CollectSubtabsList(
                        currentList,
                        group: "current",
                        mapName: "current",
                        options: options,
                        resolvePanelName: ResolvePanelName,
                        output: secondaryTabs,
                        errors: errors);
                }
                else
                {
                    var fallbackList = ReadNotifyValue<Il2CppSystem.Collections.Generic.List<SIDropdownElement<PanelSubtabInfo>>>(
                        module, "m_currentSecondaryTabsList", missing, errors);
                    if (fallbackList != null)
                    {
                        var dedup = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                        CollectDropdownRows(
                            fallbackList,
                            group: "current",
                            mapName: "current",
                            built: true,
                            options: options,
                            resolvePanelName: ResolvePanelName,
                            dedup: dedup,
                            output: secondaryTabs,
                            errors: errors);
                    }
                }
            }

            if (options.Includes("main_tabs"))
            {
                foreach (var (fieldName, label) in new[]
                {
                    ("m_mainNavigationMap", "active"),
                    ("m_clubNavigationMap", "club"),
                    ("m_nationalTeamNavigationMap", "national_team"),
                    ("m_unemployedNavigationMap", "unemployed"),
                    ("m_fantasyDraftNavigationMap", "fantasy_draft"),
                })
                {
                    var map = ReadMember<MainTabToSubtabsMap>(module, fieldName, missing, errors);
                    if (map != null && seenMainMaps.Add(map.Pointer))
                    {
                        namedMainMaps.Add((label, map));
                    }
                }
            }

            if (options.Includes("entity_tabs"))
            {
                var entityMap = ReadMember<EntityReferenceToSubtabsMap>(module, "m_entitySubtabsMap", missing, errors);
                if (entityMap != null && seenEntityMaps.Add(entityMap.Pointer))
                {
                    namedEntityMaps.Add(("entity", entityMap));
                }
            }

            if (options.Includes("bookmarks"))
            {
                foreach (var (fieldName, label) in new[]
                {
                    ("m_currentSelectedBookmarksList", "selected"),
                    ("m_allBookmarksList", "all"),
                })
                {
                    var list = ReadNotifyValue<BookmarksList>(module, fieldName, missing, errors);
                    if (list != null && seenBookmarkLists.Add(list.Pointer))
                    {
                        namedBookmarkLists.Add((label, list));
                    }
                }
                foreach (var (fieldName, label) in new[]
                {
                    ("m_possibleBookmarks", "possible"),
                    ("m_fmBookmarkList", "fm"),
                    ("m_fmNationBookmarkList", "fm_nation"),
                    ("m_fmUnemployedBookmarkList", "fm_unemployed"),
                    ("m_fmcBookmarkList", "fmc"),
                    ("m_fmcNationBookmarkList", "fmc_nation"),
                    ("m_fmcUnemployedBookmarkList", "fmc_unemployed"),
                    ("m_phoneBookmarkList", "phone"),
                    ("m_phoneNationBookmarkList", "phone_nation"),
                    ("m_phoneUnemployedBookmarkList", "phone_unemployed"),
                })
                {
                    var list = ReadMember<BookmarksList>(module, fieldName, missing, errors);
                    if (list != null && seenBookmarkLists.Add(list.Pointer))
                    {
                        namedBookmarkLists.Add((label, list));
                    }
                }
            }
        }

        // Also sweep Resources for any loaded map/bookmark ScriptableObjects not referenced by the module.
        if (options.Includes("main_tabs"))
        {
            var allMainMaps = Safe(() => Resources.FindObjectsOfTypeAll<MainTabToSubtabsMap>());
            if (allMainMaps != null)
            {
                foreach (var map in allMainMaps)
                {
                    if (map != null && seenMainMaps.Add(map.Pointer))
                    {
                        namedMainMaps.Add((Safe(() => map.name) ?? "main_map", map));
                    }
                }
            }
            foreach (var (label, map) in namedMainMaps)
            {
                mapsFound.Add("MainTabToSubtabsMap:" + label);
                CollectMainTabMap(label, map, options, ResolvePanelName, mainTabs, errors);
            }
        }

        if (options.Includes("entity_tabs"))
        {
            var allEntityMaps = Safe(() => Resources.FindObjectsOfTypeAll<EntityReferenceToSubtabsMap>());
            if (allEntityMaps != null)
            {
                foreach (var map in allEntityMaps)
                {
                    if (map != null && seenEntityMaps.Add(map.Pointer))
                    {
                        namedEntityMaps.Add((Safe(() => map.name) ?? "entity_map", map));
                    }
                }
            }
            foreach (var (label, map) in namedEntityMaps)
            {
                mapsFound.Add("EntityReferenceToSubtabsMap:" + label);
                CollectEntityMap(label, map, options, ResolvePanelName, entitySubtabs, errors);
            }
        }

        if (options.Includes("bookmarks"))
        {
            var allBookmarkLists = Safe(() => Resources.FindObjectsOfTypeAll<BookmarksList>());
            if (allBookmarkLists != null)
            {
                foreach (var list in allBookmarkLists)
                {
                    if (list != null && seenBookmarkLists.Add(list.Pointer))
                    {
                        namedBookmarkLists.Add((Safe(() => list.name) ?? "bookmarks", list));
                    }
                }
            }
            foreach (var (label, list) in namedBookmarkLists)
            {
                mapsFound.Add("BookmarksList:" + label);
                CollectBookmarksList(label, list, options, ResolvePanelName, bookmarks, errors);
            }
        }

        panelEntries.Sort((a, b) => string.Compare(
            a.TryGetValue("name", out var an) ? an as string : null,
            b.TryGetValue("name", out var bn) ? bn as string : null,
            StringComparison.OrdinalIgnoreCase));
        if (panelEntries.Count > options.Limit)
        {
            panelEntries = panelEntries.GetRange(0, options.Limit);
        }

        var reply = new Dictionary<string, object>
        {
            ["scope"] = options.Scope,
            ["filter"] = options.Filter,
            ["current"] = current,
            ["secondary_tabs"] = secondaryTabs,
            ["main_tabs"] = mainTabs,
            ["entity_subtabs"] = entitySubtabs,
            ["bookmarks"] = bookmarks,
            ["panels"] = panelEntries,
            ["counts"] = new Dictionary<string, object>
            {
                ["secondary_tabs"] = secondaryTabs.Count,
                ["main_tabs"] = mainTabs.Count,
                ["entity_subtabs"] = entitySubtabs.Count,
                ["bookmarks"] = bookmarks.Count,
                ["panels"] = panelEntries.Count,
            },
            ["diagnostics"] = new Dictionary<string, object>
            {
                ["modules_found"] = moduleList.Count,
                ["maps_found"] = mapsFound,
                ["missing"] = missing,
                ["errors"] = errors,
            },
        };
        return reply;
    }

    private static void CollectMainTabMap(
        string mapLabel,
        MainTabToSubtabsMap map,
        DiscoveryOptions.Subtabs options,
        Func<AssetReference, uint, string> resolvePanelName,
        List<Dictionary<string, object>> output,
        List<string> errors)
    {
        try
        {
            var entries = map.m_map;
            if (entries == null) return;
            for (var i = 0; i < entries.Length && output.Count < options.Limit; i++)
            {
                var info = entries[i];
                if (info == null) continue;
                var panelId = Safe(() => info.PanelID);
                var panelRef = Safe(() => info.PanelRef);
                var panelUid = Safe(() => panelId != null ? panelId.ID : 0u);
                var panelName = Safe(() => panelId?.name) ?? resolvePanelName(panelRef, panelUid);
                var assetGuid = Safe(() => panelRef?.AssetGUID);
                var (label, tid) = SafeTranslate(Safe(() => info.DisplayValue));
                var groupName = panelName ?? label ?? ("main_" + i);

                if (DiscoveryOptions.MatchesAny(options.Filter, label, panelName, assetGuid, groupName, mapLabel))
                {
                    var mainEntry = new Dictionary<string, object>
                    {
                        ["kind"] = "main_tab",
                        ["map"] = mapLabel,
                        ["group"] = groupName,
                        ["parent"] = null,
                        ["label"] = label,
                        ["panel"] = panelName,
                        ["panel_uid"] = panelUid,
                        ["asset_guid"] = string.IsNullOrEmpty(assetGuid) ? null : assetGuid,
                        ["hidden_from_nav"] = Safe(() => info.HideFromNavBar),
                        ["show_as_primary"] = Safe(() => info.ShowAsPrimaryTab),
                    };
                    if (tid > 0) mainEntry["translation_id"] = tid;
                    output.Add(mainEntry);
                }

                var subtabs = Safe(() => info.PanelSubTabsList);
                if (subtabs != null)
                {
                    CollectSubtabsList(subtabs, groupName, mapLabel, options, resolvePanelName, output, errors);
                }
            }
        }
        catch (Exception error)
        {
            NoteError(errors, "MainTabToSubtabsMap:" + mapLabel, error);
        }
    }

    private static void CollectEntityMap(
        string mapLabel,
        EntityReferenceToSubtabsMap map,
        DiscoveryOptions.Subtabs options,
        Func<AssetReference, uint, string> resolvePanelName,
        List<Dictionary<string, object>> output,
        List<string> errors)
    {
        try
        {
            var entries = map.m_map;
            if (entries == null) return;
            for (var i = 0; i < entries.Length && output.Count < options.Limit; i++)
            {
                var info = entries[i];
                if (info == null) continue;
                var refId = Safe(() => info.EntityReferenceID);
                var entityName = Safe(() => refId.GetInfo()?.Name)
                    ?? Safe(() => refId.ToString()?.Split(':')[0])
                    ?? ("entity_" + Safe(() => refId.ID));
                var subtabs = Safe(() => info.PanelSubTabsList);
                if (subtabs != null)
                {
                    CollectSubtabsList(subtabs, entityName, mapLabel, options, resolvePanelName, output, errors);
                }
            }
        }
        catch (Exception error)
        {
            NoteError(errors, "EntityReferenceToSubtabsMap:" + mapLabel, error);
        }
    }

    private static void CollectSubtabsList(
        PanelSubtabsList subtabsList,
        string group,
        string mapName,
        DiscoveryOptions.Subtabs options,
        Func<AssetReference, uint, string> resolvePanelName,
        List<Dictionary<string, object>> output,
        List<string> errors)
    {
        var dedup = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var built = Safe(() => subtabsList.m_builtSubmenus);
        if (built != null)
        {
            CollectDropdownRows(built, group, mapName, built: true, options, resolvePanelName, dedup, output, errors);
        }
        var authored = Safe(() => subtabsList.m_submenus);
        if (authored != null)
        {
            CollectDropdownRows(authored, group, mapName, built: false, options, resolvePanelName, dedup, output, errors);
        }
    }

    private static void CollectDropdownRows(
        Il2CppSystem.Collections.Generic.List<SIDropdownElement<PanelSubtabInfo>> rows,
        string group,
        string mapName,
        bool built,
        DiscoveryOptions.Subtabs options,
        Func<AssetReference, uint, string> resolvePanelName,
        HashSet<string> dedup,
        List<Dictionary<string, object>> output,
        List<string> errors)
    {
        try
        {
            var count = Math.Min(rows.Count, MaxRowsPerList);
            for (var i = 0; i < count && output.Count < options.Limit; i++)
            {
                var row = rows[i];
                if (row == null) continue;
                var parentLabel = AddSubtabEntry(row, group, mapName, parentLabel: null, built, options, resolvePanelName, dedup, output);
                var children = Safe(() => row.ChildList);
                if (children == null) continue;
                var childCount = Math.Min(children.Count, MaxRowsPerList);
                for (var j = 0; j < childCount && output.Count < options.Limit; j++)
                {
                    AddSubtabEntry(children[j], group, mapName, parentLabel ?? group, built, options, resolvePanelName, dedup, output);
                }
            }
        }
        catch (Exception error)
        {
            NoteError(errors, "SubtabsList:" + group, error);
        }
    }

    private static string AddSubtabEntry(
        SIDropdownElement<PanelSubtabInfo> row,
        string group,
        string mapName,
        string parentLabel,
        bool built,
        DiscoveryOptions.Subtabs options,
        Func<AssetReference, uint, string> resolvePanelName,
        HashSet<string> dedup,
        List<Dictionary<string, object>> output)
    {
        if (row == null) return null;
        var tab = Safe(() => row.PropertyValue);
        var (rowLabel, rowTid) = SafeTranslate(Safe(() => row.DisplayValue));
        string label = null;
        var tid = rowTid;
        string assetGuid = null;
        uint panelUid = 0;
        string panelName = null;
        int? objectId = null;
        var isAction = false;

        if (tab != null)
        {
            label = Safe(() => tab.m_translationValue);
            var (tabLabel, tabTid) = SafeTranslate(Safe(() => tab.DisplayValue));
            if (string.IsNullOrEmpty(label)) label = tabLabel;
            if (tabTid > 0) tid = tabTid;
            var panelRef = Safe(() => tab.PanelIDRef);
            assetGuid = Safe(() => panelRef?.AssetGUID);
            panelUid = Safe(() => tab.PanelUID);
            panelName = resolvePanelName(panelRef, panelUid);
            if (Safe(() => tab.IsObjectUniqueIDResolved()))
            {
                var resolved = Safe(() => tab.ObjectUniqueID);
                if (resolved >= 0) objectId = resolved;
            }
            isAction = Safe(() => tab.IsActionEntry);
        }
        if (string.IsNullOrEmpty(label)) label = rowLabel;
        if (!string.IsNullOrEmpty(label)) label = StructuredText.Unpack(label);

        var key = (parentLabel ?? "") + "|" + (assetGuid ?? "") + "|" + panelUid + "|" + (label ?? "");
        if (!dedup.Add(key)) return label;

        if (!DiscoveryOptions.MatchesAny(options.Filter, label, panelName, assetGuid, group, parentLabel, mapName))
        {
            return label;
        }

        var entry = new Dictionary<string, object>
        {
            ["kind"] = parentLabel == null ? "subtab" : "subtab_child",
            ["map"] = mapName,
            ["group"] = group,
            ["parent"] = parentLabel,
            ["label"] = label,
            ["panel"] = panelName,
            ["panel_uid"] = panelUid,
            ["asset_guid"] = string.IsNullOrEmpty(assetGuid) ? null : assetGuid,
            ["disabled"] = Safe(() => row.Disable),
            ["built"] = built,
            ["is_action"] = isAction,
        };
        if (objectId.HasValue) entry["object_id"] = objectId.Value;
        if (tid > 0) entry["translation_id"] = tid;
        output.Add(entry);
        return label;
    }

    private static void CollectBookmarksList(
        string listLabel,
        BookmarksList list,
        DiscoveryOptions.Subtabs options,
        Func<AssetReference, uint, string> resolvePanelName,
        List<Dictionary<string, object>> output,
        List<string> errors)
    {
        try
        {
            var items = Safe(() => list.m_bookmarks) ?? Safe(() => list.Bookmarks);
            if (items == null) return;
            var count = Math.Min(items.Count, MaxRowsPerList);
            for (var i = 0; i < count && output.Count < options.Limit; i++)
            {
                var bm = items[i];
                if (bm == null) continue;
                var label = Safe(() => bm.BookmarkText);
                if (string.IsNullOrEmpty(label)) label = Safe(() => bm.m_bookmarkText);
                var (translated, tid) = SafeTranslate(Safe(() => bm.m_displayValue));
                if (string.IsNullOrEmpty(label)) label = translated;

                var panelRef = Safe(() => bm.PanelIDRef);
                var mainRef = Safe(() => bm.MainPanelIDRef);
                var panelUid = Safe(() => bm.PanelUID);
                var assetGuid = Safe(() => panelRef?.AssetGUID);
                var mainGuid = Safe(() => mainRef?.AssetGUID);
                var panelName = resolvePanelName(panelRef, panelUid);
                var mainPanel = resolvePanelName(mainRef, 0);

                if (!DiscoveryOptions.MatchesAny(options.Filter, label, panelName, assetGuid, mainPanel, listLabel))
                {
                    continue;
                }

                var entry = new Dictionary<string, object>
                {
                    ["kind"] = "bookmark",
                    ["group"] = listLabel,
                    ["parent"] = mainPanel,
                    ["label"] = label,
                    ["panel"] = panelName,
                    ["panel_uid"] = panelUid,
                    ["asset_guid"] = string.IsNullOrEmpty(assetGuid) ? null : assetGuid,
                    ["main_panel"] = mainPanel,
                    ["main_asset_guid"] = string.IsNullOrEmpty(mainGuid) ? null : mainGuid,
                    ["selected"] = Safe(() => bm.IsSelected),
                    ["icon"] = Safe(() => bm.IconStyle),
                };
                if (tid > 0) entry["translation_id"] = tid;
                output.Add(entry);
            }
        }
        catch (Exception error)
        {
            NoteError(errors, "BookmarksList:" + listLabel, error);
        }
    }

    private static Dictionary<string, object> DescribePanelId(PanelID pid, Dictionary<uint, string> guidByUid)
    {
        if (pid == null) return null;
        var uid = Safe(() => pid.ID);
        guidByUid.TryGetValue(uid, out var guid);
        return new Dictionary<string, object>
        {
            ["name"] = Safe(() => pid.name),
            ["id"] = uid,
            ["asset_guid"] = guid,
        };
    }

    private static PanelID ReadNotifyPanelId(
        object target, string memberName, List<string> missing, List<string> errors) =>
        ReadNotifyValue<PanelID>(target, memberName, missing, errors);

    private static T ReadNotifyValue<T>(
        object target, string memberName, List<string> missing, List<string> errors) where T : Il2CppObjectBase
    {
        var holder = ReadRawMember(target, memberName, missing, errors);
        if (holder == null) return null;
        var valueObj = ReadRawMember(holder, "Value", null, errors);
        if (valueObj is T direct) return direct;
        if (valueObj is Il2CppObjectBase il2cpp) return Safe(() => il2cpp.TryCast<T>());
        return null;
    }

    private static T ReadMember<T>(
        object target, string memberName, List<string> missing, List<string> errors) where T : Il2CppObjectBase
    {
        var raw = ReadRawMember(target, memberName, missing, errors);
        if (raw is T direct) return direct;
        if (raw is Il2CppObjectBase il2cpp) return Safe(() => il2cpp.TryCast<T>());
        return null;
    }

    private static object ReadRawMember(
        object target, string memberName, List<string> missing, List<string> errors)
    {
        if (target == null) return null;
        const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;
        var type = target.GetType();
        try
        {
            var prop = type.GetProperty(memberName, flags);
            if (prop != null) return prop.GetValue(target);
            var field = type.GetField(memberName, flags);
            if (field != null) return field.GetValue(target);
            if (missing != null) NoteMissing(missing, type.Name + "." + memberName);
            return null;
        }
        catch (Exception error)
        {
            NoteError(errors, type.Name + "." + memberName, error);
            return null;
        }
    }

    private static (string Text, int GameId) SafeTranslate(TranslationID id)
    {
        var gameId = Safe(() => id.GameID);
        string text = gameId > 0
            ? Safe<string>(() =>
            {
                var translated = TranslationManager.Translate(gameId);
                return translated == null ? null : (string)translated;
            })
            : null;
        return (string.IsNullOrEmpty(text) ? null : text, gameId);
    }

    private static void NoteMissing(List<string> missing, string item)
    {
        if (missing.Count < MaxDiagnostics && !missing.Contains(item))
        {
            missing.Add(item);
        }
    }

    private static void NoteError(List<string> errors, string where, Exception error)
    {
        if (errors.Count < MaxDiagnostics)
        {
            errors.Add(where + ": " + error.GetType().Name + ": " + error.Message);
        }
    }

    private static T Safe<T>(Func<T> read)
    {
        try { return read(); } catch { return default; }
    }
}
