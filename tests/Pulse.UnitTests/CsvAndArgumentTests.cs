using System.Text.Json;

namespace Pulse.UnitTests;

static class CsvTests
{
    [Test]
    static void FormulaPrefixesAreNeutralized()
    {
        Assert.Equal("\"'=cmd|' /C calc'!A0\"", Csv.Field("=cmd|' /C calc'!A0"), "equals");
        Assert.Equal("\"'+1+1\"", Csv.Field("+1+1"), "plus with non-number");
        Assert.Equal("\"'@SUM(A1)\"", Csv.Field("@SUM(A1)"), "at");
        Assert.Equal("\"'\tx\"", Csv.Field("\tx"), "tab");
    }

    [Test]
    static void NumbersQuotesAndNullsAreKept()
    {
        Assert.Equal("\"-5.5\"", Csv.Field("-5.5"), "negative number not prefixed");
        Assert.Equal("\"say \"\"hi\"\"\"", Csv.Field("say \"hi\""), "quotes doubled");
        Assert.Equal("\"\"", Csv.Field(null), "null is empty");
        Assert.Equal("\"a\",\"b,c\"", Csv.Row(["a", "b,c"]), "row joins quoted fields");
    }
}

static class ArgumentTests
{
    static OperationSpec Op(string name) => Ipc.Operations.Single(o => o.Name == name);
    static Arguments Parse(string json, string op) => Arguments.Parse(JsonDocument.Parse(json).RootElement, Op(op));

    [Test]
    static void ValidArgumentsAreRead()
    {
        var args = Parse("{\"limit\":3,\"filter\":\"x\"}", "top");
        Assert.Equal(3L, args.Integer("limit"), "limit");
        Assert.Equal("x", args.Text("filter"), "filter");
        Assert.Equal(null, Arguments.Parse(null, Op("top")).Integer("limit"), "absent arguments");
        Assert.True(Parse("{\"pid\":1,\"created\":\"5\",\"arguments\":true}", "process").Flag("arguments"), "boolean flag");
    }

    [Test]
    static void InvalidArgumentsAreRejected()
    {
        Assert.Throws<ArgumentException>(() => Parse("{\"created\":\"5\"}", "process"), "pid is required");
        Assert.Throws<ArgumentException>(() => Parse("{\"pid\":1,\"created\":5}", "process"), "created must be a string");
        Assert.Throws<ArgumentException>(() => Parse("{\"pid\":1,\"created\":\"-5\"}", "process"), "created must be digits");
        Assert.Throws<ArgumentException>(() => Parse("{\"pid\":1,\"created\":\"12345678901234567890\"}", "process"), "created at most 19 digits");
        Assert.Throws<ArgumentException>(() => Parse("{\"limit\":0}", "top"), "limit lower bound");
        Assert.Throws<ArgumentException>(() => Parse("{\"limit\":1001}", "top"), "limit upper bound");
        Assert.Throws<ArgumentException>(() => Parse("{\"limit\":1.5}", "top"), "integer only");
        Assert.Throws<ArgumentException>(() => Parse("{\"filter\":\"" + new string('x', 261) + "\"}", "top"), "filter length");
        Assert.Throws<ArgumentException>(() => Parse("{\"bad\":true}", "top"), "unknown argument");
        Assert.Throws<ArgumentException>(() => Parse("{\"x\":1}", "status"), "operation without arguments");
        Assert.Throws<ArgumentException>(() => Parse("[]", "top"), "arguments must be an object");
        Assert.Throws<ArgumentException>(() => Parse("{\"pid\":1,\"created\":\"5\",\"arguments\":1}", "process"), "boolean type");
    }

    [Test]
    static void OperationTableIsConsistent()
    {
        Assert.Equal(Ipc.Operations.Length, Ipc.Operations.Select(o => o.Name).Distinct().Count(), "unique operation names");
        Assert.True(Ipc.Operations.SelectMany(o => o.Arguments).All(a => a.Type is "integer" or "string" or "boolean"), "supported argument types");
        Assert.Equal("can-quit,snapshot", string.Join(",", Ipc.Operations.Where(o => !o.Mcp).Select(o => o.Name).Order()), "CLI-only operations");
    }

    [Test]
    static void StalenessUsesThreeIntervalsOrFifteenSeconds()
    {
        var s = Samples.Snapshot(interval: 2);
        Assert.True(!Ipc.Stale(s, s.At.AddSeconds(15)), "15 s is fresh at a 2 s interval");
        Assert.True(Ipc.Stale(s, s.At.AddSeconds(16)), "16 s is stale");
        Assert.True(!Ipc.Stale(s with { Interval = 10 }, s.At.AddSeconds(30)), "three 10 s intervals");
    }
}
