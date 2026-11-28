namespace Pulse.UnitTests;

static class ThresholdTests
{
    static Snapshot Hot(int i, double? cpu = 95, double interval = 10, bool gap = false) => Samples.Snapshot(Samples.At.AddSeconds(i * 10), interval, cpu, discontinuity: gap) with { MemoryUsed = Samples.Metric(1, "bytes"), DiskFree = Samples.Metric(1e12, "bytes") };

    [Test]
    static void CpuAlertNeedsTwoObservedMinutes()
    {
        var monitor = new ThresholdMonitor();
        var raised = new List<Alert>();
        for (int i = 0; i < 11; i++)
            raised.AddRange(monitor.Observe(Hot(i)));
        Assert.Equal(0, raised.Count, "110 s is not sustained");
        raised.AddRange(monitor.Observe(Hot(11)));
        Assert.Equal(1, raised.Count(a => a.Kind == "cpu"), "alert at 120 s");
    }

    [Test]
    static void CooldownSuppressesRepeats()
    {
        var monitor = new ThresholdMonitor();
        var raised = new List<Alert>();
        for (int i = 0; i < 100; i++)
            raised.AddRange(monitor.Observe(Hot(i)));
        Assert.Equal(1, raised.Count(a => a.Kind == "cpu"), "one alert within 30 minutes");
        for (int i = 100; i < 200; i++)
            raised.AddRange(monitor.Observe(Hot(i)));
        Assert.Equal(2, raised.Count(a => a.Kind == "cpu"), "again after the cooldown");
    }

    [Test]
    static void UnknownReadingsAndGapsResetTheRun()
    {
        var monitor = new ThresholdMonitor();
        for (int i = 0; i < 5; i++)
            monitor.Observe(Hot(i));
        Assert.Equal(50.0, monitor.SustainedSeconds("cpu"), "observed time");
        monitor.Observe(Hot(5, cpu: null));
        Assert.Equal(0.0, monitor.SustainedSeconds("cpu"), "unknown reading resets");
        monitor.Observe(Hot(6));
        monitor.Observe(Hot(7, gap: true));
        Assert.Equal(0.0, monitor.SustainedSeconds("cpu"), "wall-clock gap resets");
        monitor.Observe(Hot(8, interval: 20));
        Assert.Equal(0.0, monitor.SustainedSeconds("cpu"), "interval over 15 s is not counted");
    }

    [Test]
    static void MemoryAndDiskThresholds()
    {
        var monitor = new ThresholdMonitor();
        var s = Samples.Snapshot(interval: 10, cpu: 1) with { MemoryUsed = Samples.Metric(95, "bytes"), MemoryTotal = Samples.Metric(100, "bytes"), DiskFree = Samples.Metric(1e9, "bytes") };
        var raised = new List<Alert>();
        for (int i = 0; i < 12; i++)
            raised.AddRange(monitor.Observe(s with { At = Samples.At.AddSeconds(i * 10) }));
        Assert.Equal("disk,memory", string.Join(",", raised.Select(a => a.Kind).Distinct().Order()), "memory over 90% and disk under 10 GB");
    }

    [Test]
    static void DescribeReportsCurrentAndSustainedState()
    {
        var monitor = new ThresholdMonitor();
        Assert.Equal(0, monitor.Describe(null).Length, "no snapshot");
        Assert.True(monitor.Describe(Hot(0))[0].Contains("not yet sustained"), "single hot interval");
        for (int i = 0; i < 12; i++)
            monitor.Observe(Hot(i));
        Assert.True(monitor.Describe(Hot(12))[0].Contains("120 observed seconds"), "sustained message");
    }
}
