namespace Pulse.UnitTests;

static class ResilienceTests
{
    [Test]
    static void BackoffDoublesToTheMaximumAndResets()
    {
        var b = new Backoff(TimeSpan.FromSeconds(5), TimeSpan.FromMinutes(10));
        var now = Samples.At;
        Assert.True(b.Ready(now), "ready initially");
        Assert.Equal(TimeSpan.FromSeconds(5), b.Fail(now), "first delay");
        Assert.True(!b.Ready(now.AddSeconds(4)) && b.Ready(now.AddSeconds(5)), "waits the delay");
        Assert.Equal(TimeSpan.FromSeconds(10), b.Fail(now), "doubles");
        Assert.Equal(TimeSpan.FromSeconds(20), b.Fail(now), "doubles again");
        for (int i = 0; i < 40; i++)
            b.Fail(now);
        Assert.Equal(TimeSpan.FromMinutes(10), b.Fail(now), "capped without overflow");
        b.Succeed();
        Assert.True(b.Ready(now) && b.Failures == 0, "reset on success");
        b.Defer(now, TimeSpan.FromHours(1));
        Assert.True(!b.Ready(now.AddMinutes(59)) && b.Failures == 0, "deferral is not a failure");
    }

    // B2: one recurring fault produces one notice, not one per occurrence.
    [Test]
    static void NoticeGateDeduplicatesAndRateLimits()
    {
        var gate = new NoticeGate(TimeSpan.FromMinutes(10), TimeSpan.FromSeconds(30));
        var now = Samples.At;
        Assert.True(gate.Admit("render failed", now, out _), "first notice shown");
        int shown = 0;
        for (int i = 1; i < 300; i++)
            shown += gate.Admit("render failed", now.AddSeconds(i * 2), out _) ? 1 : 0;
        Assert.Equal(0, shown, "repeats within 10 minutes suppressed");
        Assert.True(gate.Admit("render failed", now.AddMinutes(11), out int suppressed), "shown again after the repeat window");
        Assert.Equal(299, suppressed, "suppressed count reported");
        Assert.True(!gate.Admit("other", now.AddMinutes(11).AddSeconds(5), out _), "different message still spaced");
        Assert.True(gate.Admit("other", now.AddMinutes(12), out _), "different message after spacing");
    }

    // B13: shutdown waits a bounded time and names what did not stop.
    [Test]
    static async Task ShutdownWaitIsBounded()
    {
        var stuck = new TaskCompletionSource().Task;
        var faulted = Task.FromException(new InvalidOperationException("loop bug"));
        var reported = new List<string>();
        var clock = System.Diagnostics.Stopwatch.StartNew();
        int[] unfinished = await Shutdown.WaitAll([Task.CompletedTask, null, stuck, faulted, Task.FromCanceled(new CancellationToken(true))], TimeSpan.FromMilliseconds(200), (context, _) => reported.Add(context));
        Assert.True(clock.ElapsedMilliseconds < 2000, "returned within the bound");
        Assert.Equal("2", string.Join(",", unfinished), "stuck task reported");
        Assert.Equal(1, reported.Count, "fault logged, cancellation ignored");
    }

    [Test]
    static async Task ShutdownWaitReturnsPromptlyWhenAllStop()
    {
        var clock = System.Diagnostics.Stopwatch.StartNew();
        Assert.Equal(0, (await Shutdown.WaitAll([Task.Delay(50)], TimeSpan.FromSeconds(30))).Length, "nothing unfinished");
        Assert.True(clock.ElapsedMilliseconds < 5000, "did not wait for the timeout");
    }

    [Test]
    static async Task SupervisorRetriesAfterFailures()
    {
        using var stop = new CancellationTokenSource();
        int runs = 0, reports = 0;
        await Supervisor.Run("fixture", _ =>
        {
            if (++runs < 3)
                throw new NotImplementedException("iteration failure");
            stop.Cancel();
            return Task.CompletedTask;
        }, () => TimeSpan.FromMilliseconds(10), (_, _) => reports++, stop.Token);
        Assert.True(runs == 3 && reports == 2, "two failures reported, loop continued");
    }
}
