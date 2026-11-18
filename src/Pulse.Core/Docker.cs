using System.IO.Pipes;
using System.Net.Http;
using System.Text.Json;

namespace Pulse;
public record ContainerRow(string Id, string Name, string Image, string State, string Status, string Ports);
public record ContainerInventory(DateTimeOffset At, ContainerRow[] Rows, string Status, int? Total = null, int? Omitted = null);
public static class Docker
{
    public static async Task<ContainerInventory> Read(CancellationToken ct)
    {
        try
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeout.CancelAfter(TimeSpan.FromSeconds(4));
            using var handler = new SocketsHttpHandler
            {
                UseProxy = false,
                ConnectCallback = async (_, token) =>
                {
                    var pipe = new NamedPipeClientStream(".", "docker_engine", PipeDirection.InOut, PipeOptions.Asynchronous);
                    try
                    {
                        await pipe.ConnectAsync(token);
                        VerifyOwner(pipe);
                        return pipe;
                    }
                    catch
                    {
                        pipe.Dispose();
                        throw;
                    }
                }
            };
            using var client = new HttpClient(handler)
            {
                BaseAddress = new Uri("http://docker")
            };
            using var version = await Document(client, "/version", timeout.Token);
            string? api = version.RootElement.GetProperty("ApiVersion").GetString();
            if (api is null || !System.Text.RegularExpressions.Regex.IsMatch(api, @"^1\.\d{1,3}$"))
                return new(DateTimeOffset.UtcNow, [], "Unsupported Docker API version");
            using var data = await Document(client, $"/v{api}/containers/json?all=1", timeout.Token);
            int total = data.RootElement.GetArrayLength();
            var rows = data.RootElement.EnumerateArray().Take(1000).Select(c => new ContainerRow(c.GetProperty("Id").GetString()!, string.Join(", ", c.GetProperty("Names").EnumerateArray().Select(n => n.GetString())), c.GetProperty("Image").GetString()!, c.GetProperty("State").GetString()!, c.GetProperty("Status").GetString()!, c.GetProperty("Ports").GetRawText())).ToArray();
            return new(DateTimeOffset.UtcNow, rows, total > 1000 ? "partial: row limit reached" : "available", total, Math.Max(0, total - rows.Length));
        }
        catch (Exception e)when (e is IOException or HttpRequestException or OperationCanceledException or JsonException or KeyNotFoundException or InvalidOperationException or FormatException)
        {
            return new(DateTimeOffset.UtcNow, [], "Unavailable: " + e.Message);
        }
    }

    // Another local account could create \.\pipe\docker_engine while Docker is stopped. Accept only pipes owned by
    // this user (Docker Desktop backend), LocalSystem or Administrators (service-hosted engines).
    static void VerifyOwner(NamedPipeClientStream pipe)
    {
        var owner = pipe.GetAccessControl().GetOwner(typeof(System.Security.Principal.SecurityIdentifier))?.Value;
        string? self = System.Security.Principal.WindowsIdentity.GetCurrent().User?.Value;
        if (owner is null || (owner != self && owner != "S-1-5-18" && owner != "S-1-5-32-544"))
            throw new IOException("docker_engine pipe is owned by an unexpected account; refusing to read it");
    }

    static async Task<JsonDocument> Document(HttpClient client, string path, CancellationToken token)
    {
        using var response = await client.GetAsync(path, HttpCompletionOption.ResponseHeadersRead, token);
        response.EnsureSuccessStatusCode();
        if (response.Content.Headers.ContentLength > 4 * 1024 * 1024)
            throw new IOException("Docker response exceeds 4 MiB limit");
        using var stream = await response.Content.ReadAsStreamAsync(token);
        using var data = new MemoryStream();
        var buffer = new byte[8192];
        int read;
        while ((read = await stream.ReadAsync(buffer, token)) > 0)
        {
            if (data.Length + read > 4 * 1024 * 1024)
                throw new IOException("Docker response exceeds 4 MiB limit");
            data.Write(buffer, 0, read);
        }

        return JsonDocument.Parse(data.GetBuffer().AsMemory(0, (int)data.Length));
    }
}
