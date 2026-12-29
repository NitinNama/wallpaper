using System.Globalization;
using System.Text.Json.Nodes;

namespace AsciiLive.Features;

/// <summary>
/// Das Wetter vor der Tür für „Wetter in jeder Szene“. Die App fragt selbst bei Open-Meteo nach und reicht den Wallpapern nur
/// Wettercode und Wind weiter. So erfährt kein Wallpaper den Ort, und auch eigene Videos und Fotos ohne Internetzugriff bekommen Regen.
/// </summary>
internal static class WeatherService
{
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(15), MaxResponseContentBufferSize = 512 * 1024 };
    private static (string City, double Lat, double Lon)? _place; // letzter gefundener Ort, damit nicht jedes Mal gesucht wird

    /// <summary>{"type":"weather","code":61,"wind":12.5} oder null, wenn der Ort unbekannt ist. Wirft bei Netzwerkfehlern.</summary>
    public static async Task<string?> GetAsync(string city, double? lat, double? lon, string lang)
    {
        if (lat == null || lon == null)
        {
            city = city.Trim();
            if (city.Length == 0) return null;
            if (_place is not { } known || known.City != city)
            {
                var hit = (await Read($"https://geocoding-api.open-meteo.com/v1/search?count=1&language={lang}&name={Uri.EscapeDataString(city)}"))?["results"]?[0];
                if (hit == null) return null;
                _place = known = (city, hit["latitude"]!.GetValue<double>(), hit["longitude"]!.GetValue<double>());
            }
            lat = known.Lat; lon = known.Lon;
        }
        var now = (await Read(string.Create(CultureInfo.InvariantCulture, $"https://api.open-meteo.com/v1/forecast?latitude={lat:0.###}&longitude={lon:0.###}&current=weather_code,wind_speed_10m")))?["current"];
        if (now?["weather_code"] is not JsonValue code) return null;
        double wind = now["wind_speed_10m"] is JsonValue w && w.TryGetValue<double>(out var x) ? x : 0;
        return string.Create(CultureInfo.InvariantCulture, $"{{\"type\":\"weather\",\"code\":{code.GetValue<int>()},\"wind\":{wind:0.#}}}");
    }

    private static async Task<JsonNode?> Read(string url)
    {
        using var r = await Http.GetAsync(url);
        r.EnsureSuccessStatusCode();
        return JsonNode.Parse(await r.Content.ReadAsStringAsync());
    }
}
