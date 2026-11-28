using System.Text.Json;

namespace Pulse.UnitTests;

// B12: a damaged settings file falls back to the backup, then to defaults, and the user is told.
static class SettingsTests
{
    static string File_ => DataPaths.SettingsFile;

    [Test]
    static void MissingFileGivesDefaultsWithoutNotice()
    {
        var s = DataPaths.Load(out var notice);
        Assert.Equal(new Settings(), s, "defaults");
        Assert.Equal(null, notice, "first run is not a recovery");
        Assert.Equal(null, DataPaths.TakeRecoveryNotice(), "nothing pending");
    }

    [Test]
    static void SaveAndLoadRoundTripAndKeepABackup()
    {
        var first = new Settings(Integrations: true, IntervalSeconds: 5, ProjectRoots: [@"C:\code"]);
        DataPaths.Save(first);
        DataPaths.Save(first with { IntervalSeconds = 3 });
        var loaded = DataPaths.Load(out var notice);
        Assert.Equal(3, loaded.IntervalSeconds, "latest value");
        Assert.True(loaded.Integrations && loaded.ProjectRoots is [@"C:\code"], "fields kept");
        Assert.Equal(null, notice, "healthy file");
        Assert.Equal(5, JsonSerializer.Deserialize<Settings>(File.ReadAllText(File_ + ".bak"))!.IntervalSeconds, "previous version in .bak");
    }

    [Test]
    static void DamagedFileFallsBackToBackup()
    {
        DataPaths.Save(new Settings(Integrations: true, RetentionDays: 30));
        DataPaths.Save(new Settings(Integrations: true, RetentionDays: 31));
        File.WriteAllText(File_, "{\"Integrations\":tr");
        var loaded = DataPaths.Load(out var notice);
        Assert.Equal(30, loaded.RetentionDays, "backup values");
        Assert.True(notice is not null && notice.Contains("settings.json.bak"), "user is told: " + notice);
        Assert.Equal(notice, DataPaths.TakeRecoveryNotice(), "notice pending once");
        Assert.Equal(null, DataPaths.TakeRecoveryNotice(), "consumed");
        Assert.Equal("{\"Integrations\":tr", File.ReadAllText(File_ + ".damaged"), "damaged file kept");
        Assert.Equal(30, DataPaths.Load(out var again).RetentionDays, "repaired file now loads");
        Assert.Equal(null, again, "no second notice");
    }

    [Test]
    static void SaveAfterRecoveryDoesNotOverwriteTheBackupWithDamage()
    {
        DataPaths.Save(new Settings(RetentionDays: 30));
        DataPaths.Save(new Settings(RetentionDays: 31));
        File.WriteAllText(File_, "garbage");
        DataPaths.Load(out _);
        DataPaths.Save(new Settings(RetentionDays: 40));
        Assert.Equal(30, JsonSerializer.Deserialize<Settings>(File.ReadAllText(File_ + ".bak"))!.RetentionDays, "backup holds the recovered settings, not garbage");
    }

    [Test]
    static void DamagedFileAndBackupFallBackToDefaults()
    {
        Directory.CreateDirectory(DataPaths.Root);
        File.WriteAllText(File_, "null");
        File.WriteAllText(File_ + ".bak", "[1,2]");
        var loaded = DataPaths.Load(out var notice);
        Assert.Equal(new Settings(), loaded, "defaults");
        Assert.True(notice is not null && notice.Contains("default settings"), "user is told: " + notice);
        Assert.True(!File.Exists(File_) && File.Exists(File_ + ".damaged"), "unusable file moved aside");
    }

    [Test]
    static void HostReportsRecoveredSettingsUntilSaved()
    {
        Directory.CreateDirectory(DataPaths.Root);
        File.WriteAllText(File_, "{");
        var host = new MonitorHost();
        Assert.True(host.StartupNotice is not null, "startup notice");
        Assert.True(host.Failure?.Contains("Settings could not be read") == true, "reported in health: " + host.Failure);
        host.Configure(host.Settings);
        Assert.Equal(null, host.Failure, "cleared once settings are saved");
    }
}
