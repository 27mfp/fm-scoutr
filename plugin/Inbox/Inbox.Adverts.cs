using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using SI.Bindable;
using SI.Core;
using SI.Interop;

namespace FmAgent;

internal static partial class Inbox
{
    private const int MaxStaffAdvertRows = 256;

    private sealed class AdvertsState
    {
        public int PropIndex;
        public Channel Pending;
        public long PendingStartedAt;
        public string HumanClubId;
        public string HumanTeamId;
        public int? CreatedCount;
        public int? CurrentCount;
        public int ObservedRows;
        public bool Complete = true;
        public int UnresolvedRows;
        public readonly List<(InteropReference Team, int? JobType, string Role)> RawRows = new();
        public int RowIndex;
        public int RowStep; // 0 = Team.Club, 1 = Team.Name
        public bool CurTeamClubResolved;
        public string CurTeamClubId;
        public string CurTeamName;
        public readonly List<Dictionary<string, object>> OwnAdverts = new();
    }

    private static readonly string[] AdvertHumanProps =
    {
        "Club",
        "HumanJobCentreCreatedAdvertsCount",
        "HumanJobCentreCurrentAdvertsCount",
        "HumanJobCentreCurrentAdverts",
    };

    /// <summary>
    /// Read-only: reads the active manager's Job Centre counts and listings from
    /// HumanJobCentreCreatedAdvertsCount, HumanJobCentreCurrentAdvertsCount, and
    /// HumanJobCentreCurrentAdverts, filtering rows whose Team belongs to the managed club.
    /// </summary>
    public static Task<object> BeginStaffAdvertsList()
    {
        var job = BeginJob(Mode.Adverts, false, false);
        job.Adverts = new AdvertsState();
        return job.Completion.Task;
    }

    private static void FinishAdvertsReply(Job job, AdvertsState st)
    {
        if (st.CurrentCount.HasValue && st.ObservedRows != st.CurrentCount.Value)
            st.Complete = false;
        job.Reply = new Dictionary<string, object>
        {
            ["complete"] = st.Complete,
            ["human_club_id"] = st.HumanClubId,
            ["human_team_id"] = st.HumanTeamId,
            ["created_count"] = st.CreatedCount,
            ["current_count"] = st.CurrentCount,
            ["observed_rows"] = st.ObservedRows,
            ["unresolved_rows"] = st.UnresolvedRows,
            ["own_adverts"] = st.OwnAdverts,
        };
        job.Step = Step.Cleanup;
    }

    private static void AdvanceAdvertRow(AdvertsState st)
    {
        st.CurTeamClubResolved = false;
        st.CurTeamClubId = null;
        st.CurTeamName = null;
        st.RowStep = 0;
        st.RowIndex++;
    }

    private static bool AdvertsStep(Job job)
    {
        var st = job.Adverts;
        if (st.HumanTeamId == null && job.Team != null)
        {
            try { st.HumanTeamId = job.Team.GetPersistentIdentity(); } catch { }
        }

        // Phase 0: read Club, counts, and HumanJobCentreCurrentAdverts from Human.
        if (st.PropIndex < AdvertHumanProps.Length)
        {
            if (st.Pending != null)
            {
                if (!st.Pending.Ready && Environment.TickCount64 - st.PendingStartedAt < ValuesTimeoutMs)
                    return false;
                var ch = st.Pending;
                st.Pending = null;
                var pname = AdvertHumanProps[st.PropIndex];
                if (!ch.Ready)
                {
                    job.Sweep.Add(ch);
                    throw new TimeoutException("the game did not deliver " + pname + " in time");
                }
                if (ch.Value != null && !ch.Value.IsNull)
                {
                    if (pname == "Club")
                    {
                        try { st.HumanClubId = ReferenceOf(ch)?.GetPersistentIdentity(); } catch { }
                    }
                    else if (pname == "HumanJobCentreCreatedAdvertsCount")
                    {
                        st.CreatedCount = ParseInt(ch.Value);
                    }
                    else if (pname == "HumanJobCentreCurrentAdvertsCount")
                    {
                        st.CurrentCount = ParseInt(ch.Value);
                    }
                    else if (pname == "HumanJobCentreCurrentAdverts")
                    {
                        ExtractAdvertRows(st, ch.Value);
                    }
                }
                job.Sweep.Add(ch);
                st.PropIndex++;
                return true;
            }

            job.Budget--;
            var name = AdvertHumanProps[st.PropIndex];
            var field = new Field { Key = name, Kind = FieldKind.Value };
            if (!TryProperty(field) || !job.Human.AcceptsProperty(field.Id))
            {
                if (name != "Club")
                    throw new InvalidOperationException("the active manager does not accept " + name);
                st.PropIndex++;
                return true;
            }
            st.Pending = OpenChannel(job, job.Human, field, job.Human, job.Team);
            st.PendingStartedAt = Environment.TickCount64;
            return true;
        }

        // Short-circuit Phase 1 when the listing is already incomplete or has no club owner
        // (for example unemployed or national-team managers), avoiding pointless hydration.
        if (st.Pending == null)
        {
            if (st.CurrentCount.HasValue && st.ObservedRows != st.CurrentCount.Value)
                st.Complete = false;
            if (!st.Complete || string.IsNullOrEmpty(st.HumanClubId))
            {
                FinishAdvertsReply(job, st);
                return true;
            }
        }

        // Phase 1: hydrate Team.Club and Team.Name for each listing so own-club adverts
        // (including youth/reserve teams under the same club) are identified accurately.
        if (st.Pending != null)
        {
            if (!st.Pending.Ready && Environment.TickCount64 - st.PendingStartedAt < 2000)
                return false;
            var ch = st.Pending;
            st.Pending = null;
            if (st.RowStep == 0)
            {
                if (ch.Ready)
                {
                    if (ch.Value == null || ch.Value.IsNull)
                    {
                        // Delivered null Club (e.g. a public national-team vacancy): resolved non-club row.
                        st.CurTeamClubResolved = true;
                        st.CurTeamClubId = null;
                    }
                    else
                    {
                        string cid = null;
                        try { cid = ReferenceOf(ch)?.GetPersistentIdentity(); } catch { }
                        if (!string.IsNullOrEmpty(cid))
                        {
                            st.CurTeamClubResolved = true;
                            st.CurTeamClubId = cid;
                        }
                    }
                }
            }
            else if (st.RowStep == 1 && ch.Ready && ch.Value != null && !ch.Value.IsNull)
            {
                st.CurTeamName = CleanString(ch.Value);
            }
            job.Sweep.Add(ch);
            st.RowStep++;
            return true;
        }

        if (st.RowIndex >= st.RawRows.Count)
        {
            FinishAdvertsReply(job, st);
            return true;
        }

        var cur = st.RawRows[st.RowIndex];
        if (cur.Team == null)
        {
            st.UnresolvedRows++;
            AdvanceAdvertRow(st);
            return true;
        }

        // Only hydrate Team.Name once we know the row belongs to the managed club.
        if (st.RowStep == 1)
        {
            if (!st.CurTeamClubResolved)
            {
                st.UnresolvedRows++;
                AdvanceAdvertRow(st);
                return true;
            }
            if (!string.Equals(st.CurTeamClubId, st.HumanClubId, StringComparison.Ordinal))
            {
                AdvanceAdvertRow(st);
                return true;
            }
        }

        if (st.RowStep >= 2)
        {
            st.OwnAdverts.Add(new Dictionary<string, object>
            {
                ["role"] = cur.Role,
                ["team"] = st.CurTeamName,
                ["job_type"] = cur.JobType,
            });
            AdvanceAdvertRow(st);
            return true;
        }

        job.Budget--;
        var propName = st.RowStep == 0 ? "Club" : "Name";
        var pf = new Field { Key = propName, Kind = FieldKind.Value };
        if (!TryProperty(pf))
        {
            // Cannot resolve property id: leave CurTeamClubResolved = false so RowStep 1 fails closed.
            st.RowStep++;
            return true;
        }
        if (!cur.Team.AcceptsProperty(pf.Id))
        {
            // A non-club team (e.g. national team) does not accept Club; mark resolved non-club.
            if (st.RowStep == 0)
            {
                st.CurTeamClubResolved = true;
                st.CurTeamClubId = null;
            }
            st.RowStep++;
            return true;
        }
        st.Pending = TryOpenChannel(job, cur.Team, pf, job.Human, job.Team);
        st.PendingStartedAt = Environment.TickCount64;
        if (st.Pending == null)
        {
            // Channel open failed: leave CurTeamClubResolved = false so RowStep 1 increments UnresolvedRows.
            st.RowStep++;
        }
        return true;
    }

    private static void ExtractAdvertRows(AdvertsState st, TypedValue listValue)
    {
        var count = CountOf(listValue);
        st.ObservedRows = count;
        if (count > MaxStaffAdvertRows)
        {
            st.Complete = false;
            count = MaxStaffAdvertRows;
        }
        var teamProp = TryPropertyId("Team");
        var jobStringProp = TryPropertyId("JobString");
        for (var i = 0; i < count; i++)
        {
            var elem = ResolveRow(listValue, i);
            var rec = RecordOf(elem);
            if (rec == null)
            {
                st.UnresolvedRows++;
                continue;
            }
            InteropReference teamRef = null;
            if (teamProp.HasValue)
            {
                var tv = RecordValue(rec, teamProp.Value);
                teamRef = Raw(tv)?.TryCast<InteropReference>();
            }
            var jobType = RecordInt(rec, "JobType");
            string role = null;
            if (jobStringProp.HasValue)
            {
                var jsv = RecordValue(rec, jobStringProp.Value);
                var jsRec = RecordOf(jsv);
                role = jsRec != null
                    ? (RecordText(jsRec, "DisplayValue") ?? RecordScalar(jsRec, "DisplayValue"))
                    : CleanString(jsv);
            }
            st.RawRows.Add((teamRef, jobType, role));
        }
    }
}
