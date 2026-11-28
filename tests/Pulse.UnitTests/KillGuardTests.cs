namespace Pulse.UnitTests;

// The kill-guard matrix (docs/KILL-GUARD.md). Each rule is checked alone against an otherwise allowed target,
// so a test fails if a rule is removed, weakened or starts blocking something it should not.
static class KillGuardTests
{
    const int Self = 5000;
    const string Windows = @"C:\Windows";
    static readonly ProcessRow Target = new(4242, 638_000_000_000_000_123, "editor", @"C:\Users\me\AppData\Local\Editor\editor.exe", 1, 1, 1, 1, "available");

    // An ordinary same-user GUI app: every rule passes.
    static Actions.GuardFacts Allowed => new(Target.Pid, Target.Created, Self, Critical: false, Target.Path, ExecutableAccessDenied: false, SameUser: true, HostsService: false, InRequestingAncestry: false, AncestryProblem: null, HasMainWindow: true, Windows);

    static void Blocked(Actions.GuardFacts facts, string reason, ProcessRow? row = null)
    {
        var a = Actions.Evaluate(row ?? Target, facts);
        Assert.Equal("blocked", a.Verdict, reason);
        Assert.Equal(reason, string.Join(" | ", a.Reasons), "reason");
        Assert.True(!a.GracefulAvailable && !a.ForceAvailable, "no action offered when blocked");
    }

    [Test]
    static void OrdinarySameUserAppNeedsHumanReview()
    {
        var a = Actions.Evaluate(Target, Allowed);
        Assert.Equal("human_review", a.Verdict, "verdict");
        Assert.True(a.GracefulAvailable && a.ForceAvailable, "both actions offered");
        Assert.True(a.Reasons.Single().Contains("Human confirmation is required"), "explains review");
        Assert.Equal(Target.Created, a.Created, "identity echoed");
    }

    [Test]
    static void WindowlessAppOffersForceOnly()
    {
        var a = Actions.Evaluate(Target, Allowed with { HasMainWindow = false });
        Assert.True(a.Verdict == "human_review" && !a.GracefulAvailable && a.ForceAvailable, "graceful close needs a window");
    }

    [Test]
    static void Self_() => Blocked(Allowed with { Pid = Self }, "The monitor and system processes are protected", Target with { Pid = Self });

    [Test]
    static void SystemPidsUpToFour()
    {
        foreach (int pid in new[] { 0, 4 })
            Blocked(Allowed with { Pid = pid }, "The monitor and system processes are protected", Target with { Pid = pid });
        Assert.Equal("human_review", Actions.Evaluate(Target with { Pid = 5 }, Allowed with { Pid = 5 }).Verdict, "PID 5 is not special");
    }

    [Test]
    static void CriticalProcess() => Blocked(Allowed with { Critical = true }, "Windows critical process");

    [Test]
    static void UnknownCriticalStatus() => Blocked(Allowed with { Critical = null }, "Critical-process status is unknown");

    [Test]
    static void WindowsDirectoryExecutable()
    {
        Blocked(Allowed with { ExecutablePath = @"C:\Windows\System32\notepad.exe" }, "Windows system executables are protected");
        Blocked(Allowed with { ExecutablePath = @"c:\windows\explorer.exe" }, "Windows system executables are protected");
        Blocked(Allowed with { ExecutablePath = @"C:\Windows\x.exe", WindowsDirectory = @"C:\Windows\" }, "Windows system executables are protected");
        Assert.Equal("human_review", Actions.Evaluate(Target, Allowed with { ExecutablePath = @"C:\WindowsApps\x.exe" }).Verdict, "prefix match is by directory, not by string");
    }

    [Test]
    static void UnknownOrDeniedExecutable()
    {
        Blocked(Allowed with { ExecutablePath = null }, "Executable identity unavailable");
        Blocked(Allowed with { ExecutablePath = null, ExecutableAccessDenied = true }, "Executable access denied");
    }

    [Test]
    static void OtherUser() => Blocked(Allowed with { SameUser = false }, "Other-user or unresolved process owner");

    [Test]
    static void ServiceHost()
    {
        Blocked(Allowed with { HostsService = true }, "Windows service process; manage it through Services");
        Blocked(Allowed with { HostsService = null }, "Cannot establish whether this process hosts a Windows service");
    }

    [Test]
    static void RequestingAncestry()
    {
        Blocked(Allowed with { InRequestingAncestry = true }, "The monitor's requesting process ancestry is protected");
        Blocked(Allowed with { AncestryProblem = "Requesting ancestry cannot be verified" }, "Requesting ancestry cannot be verified");
        Blocked(Allowed with { AncestryProblem = "Requesting ancestry cannot be inspected" }, "Requesting ancestry cannot be inspected");
    }

    [Test]
    static void PidReuse() => Blocked(Allowed with { StartTicks = Target.Created + 1 }, "PID now identifies a different process instance");

    [Test]
    static void EveryFailedRuleIsReportedInOrder()
    {
        var a = Actions.Evaluate(Target with { Pid = 4 }, new(4, 1, Self, null, null, true, false, null, true, "Requesting ancestry cannot be verified", true, Windows));
        Assert.Equal("PID now identifies a different process instance|The monitor and system processes are protected|Critical-process status is unknown|Executable access denied|Other-user or unresolved process owner|Cannot establish whether this process hosts a Windows service|The monitor's requesting process ancestry is protected|Requesting ancestry cannot be verified", string.Join("|", a.Reasons), "all reasons");
    }

    [Test]
    static void HumanConfirmationIsMandatory()
    {
        Assert.Equal("refused", Actions.Precheck(Target, false, false, null)?.Status, "graceful without confirmation");
        Assert.Equal("refused", Actions.Precheck(Target, true, false, Target.Name)?.Status, "force without confirmation even with the name");
        Assert.Equal(null, Actions.Precheck(Target, false, true, null), "confirmed graceful close needs no name");
    }

    [Test]
    static void ForceRequiresTheExactTypedName()
    {
        Assert.Equal(null, Actions.Precheck(Target, true, true, "editor"), "exact name");
        foreach (var typed in new string?[] { null, "", "Editor", "editor ", "edit" })
            Assert.Equal("Type the exact process name to confirm force termination", Actions.Precheck(Target, true, true, typed)?.Message, $"'{typed}' refused");
    }

    [Test]
    static void ExecuteRefusesBeforeTouchingAnyProcess()
    {
        // PID 0 never exists as a user process; refusal must come from the precheck, not a lookup failure.
        Assert.Equal("refused", Actions.Execute(Target with { Pid = 0 }, true, false, "editor").Status, "noninteractive");
        Assert.Equal("refused", Actions.Execute(Target with { Pid = 0 }, true, true, "wrong").Status, "wrong name");
    }
}
