using System.Text.Json.Nodes;

namespace AsciiLive.Features;

/// <summary>
/// Fokus-Modus: Arbeiten und Pause im Wechsel. Gespeichert ist nur der Startzeitpunkt; Galerie, App und Wallpaper rechnen daraus
/// dasselbe aus. So läuft die Uhr auch nach einem Neustart richtig weiter.
/// </summary>
public sealed class FocusTimer
{
    /// <summary>Beginn in Millisekunden seit 1970 (wie Date.now() im Wallpaper).</summary>
    public long Start { get; set; }
    public int Work { get; set; } = 25;
    public int Rest { get; set; } = 5;
    /// <summary>Angehalten nach so vielen Millisekunden, 0 = läuft.</summary>
    public long Held { get; set; }

    public static FocusTimer? FromJson(JsonNode? n)
    {
        if (n is not JsonObject o) return null;
        long L(string k) => o[k] is JsonValue v && v.TryGetValue<double>(out var x) && x is > 0 and < 1e15 ? (long)x : 0;
        var f = new FocusTimer { Start = L("start"), Work = (int)Math.Clamp(L("work"), 1, 180), Rest = (int)Math.Clamp(L("rest"), 1, 180), Held = L("held") };
        return f.Start == 0 ? null : f;
    }

    public JsonObject ToJson() => new() { ["start"] = Start, ["work"] = Work, ["rest"] = Rest, ["held"] = Held };

    public static string Message(FocusTimer? f) => new JsonObject { ["type"] = "focus", ["focus"] = f?.ToJson() }.ToJsonString();

    /// <summary>Laufende Nummer der Phase; gerade = Arbeiten, ungerade = Pause.</summary>
    public long Phase(DateTimeOffset now)
    {
        long el = Math.Max(0, Held > 0 ? Held : now.ToUnixTimeMilliseconds() - Start), w = Work * 60000L, r = Rest * 60000L;
        return el / (w + r) * 2 + (el % (w + r) < w ? 0 : 1);
    }
}
