namespace FmAgent;

/// <summary>Budget for starting another work slice, not for preempting an in-flight call.</summary>
internal static class InboxWatchdog
{
    // Cleanup is dispatched separately. Build is already assembling the result; neither
    // should lose the reply because cleanup/build extends beyond the collection deadline.
    internal static bool Expired(bool building, long now, long deadline) =>
        !building && now > deadline;
}
