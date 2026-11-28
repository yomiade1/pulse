namespace Pulse.UnitTests;

static class AccountingTests
{
    [Test]
    static void CpuIsMachineNormalized() => Assert.Equal(25, Accounting.Cpu(0, 2, 2, 4), "2 CPU seconds over 2 s on 4 cores");

    [Test]
    static void CpuIsClampedToHundred() => Assert.Equal(100, Accounting.Cpu(0, 100, 1, 1), "clamp");

    [Test]
    static void CpuRejectsResetsGapsAndBadInput()
    {
        Assert.Equal(null, Accounting.Cpu(2, 1, 2, 4), "counter reset");
        Assert.Equal(null, Accounting.Cpu(0, 1, 0, 4), "zero interval");
        Assert.Equal(null, Accounting.Cpu(0, 1, 20, 4), "sleep gap over 15 s");
        Assert.Equal(null, Accounting.Cpu(0, 1, 2, 0), "no cores");
    }

    [Test]
    static void RateRejectsResetsAndGaps()
    {
        Assert.Equal(25, Accounting.Rate(50, 100, 2), "bytes per second");
        Assert.Equal(null, Accounting.Rate(100, 50, 2), "counter reset");
        Assert.Equal(null, Accounting.Rate(0, 50, 16), "gap");
    }

    [Test]
    static void IdentityUsesPathCaseInsensitivelyOrIsolatesUnknownPaths()
    {
        Assert.Equal(@"C:\A.EXE", Accounting.Identity(Samples.Process(1, @"c:\a.exe")), "path identity");
        var unknown = Samples.Process(7, null);
        Assert.Equal($"unknown:7:{unknown.Created}", Accounting.Identity(unknown), "unknown path keyed by pid and creation");
    }

    [Test]
    static void GroupKeepsDistinctIdentities()
    {
        var groups = Accounting.Group([Samples.Process(1, @"C:\a\app.exe"), Samples.Process(2, @"C:\b\app.exe"), Samples.Process(3, null, created: 1), Samples.Process(3, null, created: 2)]);
        Assert.Equal(4, groups.Length, "display names and reused PIDs are not merged");
        Assert.Equal(1, Accounting.Group([Samples.Process(1, @"C:\a.exe"), Samples.Process(2, @"c:\A.exe")]).Length, "Windows path casing");
    }

    // B3: a new member process without a reading must not blank the whole app.
    [Test]
    static void GroupSumsKnownCpuAndFlagsPartial()
    {
        var app = Accounting.Group([Samples.Process(1, @"C:\b.exe", cpu: 10), Samples.Process(2, @"C:\b.exe", cpu: 5.5), Samples.Process(3, @"C:\b.exe", cpu: null)]).Single();
        Assert.Near(15.5, app.Cpu, "sum of known readings");
        Assert.Equal(1, app.CpuUnavailable, "members without a reading");
        Assert.True(app.CpuPartial, "partial flag");
        Assert.Equal(3, app.Processes, "member count");
    }

    [Test]
    static void GroupCpuIsNullOnlyWhenNoMemberHasAReading()
    {
        var app = Accounting.Group([Samples.Process(1, @"C:\b.exe", cpu: null), Samples.Process(2, @"C:\b.exe", cpu: null)]).Single();
        Assert.Equal(null, app.Cpu, "no readings");
        Assert.Equal(2, app.CpuUnavailable, "both unavailable");
        Assert.True(!app.CpuPartial, "an unknown value is not partial");
        var full = Accounting.Group([Samples.Process(1, @"C:\c.exe", cpu: 0)]).Single();
        Assert.True(full.Cpu == 0 && !full.CpuPartial && full.CpuUnavailable == 0, "complete zero reading");
    }

    [Test]
    static void GroupOrdersByCpuWithUnknownLast()
    {
        var groups = Accounting.Group([Samples.Process(1, @"C:\low.exe", cpu: 1), Samples.Process(2, @"C:\none.exe", cpu: null), Samples.Process(3, @"C:\high.exe", cpu: 9), Samples.Process(4, @"C:\high.exe", cpu: null)]);
        Assert.Equal(@"C:\HIGH.EXE,C:\LOW.EXE,C:\NONE.EXE", string.Join(",", groups.Select(g => g.Identity)), "partial apps rank by their known CPU");
    }

    [Test]
    static void GroupMemoryCountsUnavailableMembers()
    {
        var app = Accounting.Group([Samples.Process(1, @"C:\m.exe", privateBytes: 100), Samples.Process(2, @"C:\m.exe", privateBytes: null)]).Single();
        Assert.Equal(100L, app.PrivateBytes, "known memory summed");
        Assert.Equal(1, app.MemoryUnavailable, "unavailable memory counted");
        Assert.Equal(null, Accounting.Group([Samples.Process(1, @"C:\n.exe", privateBytes: null)]).Single().PrivateBytes, "all unknown stays unknown");
    }
}
