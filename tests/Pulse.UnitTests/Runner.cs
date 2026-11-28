using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Pulse.UnitTests;

[AttributeUsage(AttributeTargets.Method)]
sealed class TestAttribute : Attribute
{
}

sealed class SkipException(string reason) : Exception(reason);

static class Assert
{
    public static void True(bool condition, string message)
    {
        if (!condition)
            throw new Exception(message);
    }

    public static void Equal<T>(T expected, T actual, string message)
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
            throw new Exception($"{message}: expected {Show(expected)}, got {Show(actual)}");
    }

    public static void Near(double expected, double? actual, string message, double tolerance = 1e-9)
    {
        if (actual is not { } value || Math.Abs(expected - value) > tolerance)
            throw new Exception($"{message}: expected {expected}, got {Show(actual)}");
    }

    public static TException Throws<TException>(Action action, string message)
        where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException e)
        {
            return e;
        }
        catch (Exception e)
        {
            throw new Exception($"{message}: expected {typeof(TException).Name}, got {e.GetType().Name}: {e.Message}");
        }

        throw new Exception($"{message}: expected {typeof(TException).Name}, nothing was thrown");
    }

    public static void Skip(string reason) => throw new SkipException(reason);
    static string Show(object? value) => value is null ? "null" : value is string s ? $"\"{s}\"" : value.ToString()!;
}

// Each test gets an isolated PULSE_DATA_DIR that is removed afterwards.
static class TempData
{
    public static string Directory { get; private set; } = "";

    public static void Enter()
    {
        Directory = Path.Combine(Path.GetTempPath(), "pulse-unit-" + Guid.NewGuid().ToString("N"));
        System.IO.Directory.CreateDirectory(Directory);
        Environment.SetEnvironmentVariable("PULSE_DATA_DIR", Directory);
        DataPaths.TakeRecoveryNotice();
    }

    public static void Leave()
    {
        Environment.SetEnvironmentVariable("PULSE_DATA_DIR", null);
        try
        {
            System.IO.Directory.Delete(Directory, true);
        }
        catch (IOException)
        {
        }
    }
}

static class Program
{
    // History binds to winsqlite3.dll, which ships with Windows. Elsewhere the system SQLite is used so the
    // same history logic can be tested on Linux build machines.
    [ModuleInitializer]
    internal static void MapSqlite()
    {
        if (OperatingSystem.IsWindows())
            return;
        DllImportResolver resolver = (name, _, _) => name == "winsqlite3.dll" && NativeLibrary.TryLoad("libsqlite3.so.0", out var handle) ? handle : IntPtr.Zero;
        NativeLibrary.SetDllImportResolver(typeof(History).Assembly, resolver);
        NativeLibrary.SetDllImportResolver(typeof(Program).Assembly, resolver);
    }

    static int Main(string[] args)
    {
        if (args.Contains("--write-contracts"))
        {
            ContractTests.Write().GetAwaiter().GetResult();
            return 0;
        }

        string? filter = args.FirstOrDefault(a => !a.StartsWith("--", StringComparison.Ordinal));
        var tests = typeof(Program).Assembly.GetTypes().SelectMany(t => t.GetMethods(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)).Where(m => m.GetCustomAttribute<TestAttribute>() is not null).Select(m => (Name: m.DeclaringType!.Name + "." + m.Name, Method: m)).Where(t => filter is null || t.Name.Contains(filter, StringComparison.OrdinalIgnoreCase)).OrderBy(t => t.Name, StringComparer.Ordinal).ToArray();
        int passed = 0, failed = 0, skipped = 0;
        foreach (var (name, method) in tests)
        {
            TempData.Enter();
            try
            {
                if (method.Invoke(null, null) is Task task)
                    task.GetAwaiter().GetResult();
                passed++;
                Console.WriteLine("  pass  " + name);
            }
            catch (Exception e)when ((e is TargetInvocationException t ? t.InnerException : e) is SkipException skip)
            {
                skipped++;
                Console.WriteLine("  skip  " + name + ": " + skip.Message);
            }
            catch (Exception e)
            {
                failed++;
                var inner = e is TargetInvocationException { InnerException: { } x } ? x : e;
                Console.WriteLine("  FAIL  " + name + ": " + inner.Message);
                Console.Error.WriteLine(inner);
            }
            finally
            {
                TempData.Leave();
            }
        }

        Console.WriteLine($"{passed} passed, {failed} failed, {skipped} skipped ({RuntimeInformation.OSDescription})");
        return failed > 0 || tests.Length == 0 ? 1 : 0;
    }
}
