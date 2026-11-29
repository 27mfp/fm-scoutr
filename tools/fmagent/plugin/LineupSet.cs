namespace FmAgent;

/// <summary>
/// The bridge's <c>lineup_set</c> op: put a chosen player into the slot the tactics screen has
/// selected, through the game's own bindings.
///
/// The player arrives as the identity the event log read off a pick
/// (<c>FM.UI.PersonReference</c>, e.g. <c>825307168:28,…</c>), and the reference object itself is
/// the one the game delivered — <see cref="EventLog"/> remembers it, nothing is fabricated. The
/// slot is the screen's own selection (<c>TacticsTeamSelectionIndexReference.GetInstance()</c>).
///
/// The address is not a pointer found by walking the tree: the slot object is never a value in the
/// bindings tree (proven live, with anonymous nodes included), while the record the screen binds
/// for it is, named and carrying the slot's <c>Index</c>. So the op walks by name and index, and
/// writes <c>bindings.Set(ref slotKey, ref "Player", person, NodeFlags.None, SetFlags.Default)</c>
/// on every node that holds the slot. The index comes from the pick that named the player (a pick's
/// record is <c>{DynamicNumber, DynamicReference}</c>); with no pick there is no index, and the op
/// refuses rather than guessing one. The work spans frames, which is why it lives in
/// <see cref="Inbox"/>'s job steps; the reply is the write and the read-back of the slot's Player.
/// </summary>
internal static class LineupSet
{
    public static object Run(string identity) => Inbox.BeginLineupSet(identity);
}
