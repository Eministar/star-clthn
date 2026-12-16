// Only index the two Freemode subarchives. All game data stays in x64v.rpf.
// CodeWalker.Core and its dependencies are supplied by the local installation.
using System.Reflection;
using System.Text.Json;

if (args.Length != 2) return 2;
try {
var root = Path.GetFullPath(args[0]);
var library = Path.GetFullPath(args[1]);
if (!Path.GetFileName(library).Equals("CodeWalker.Core.dll", StringComparison.OrdinalIgnoreCase)) return 2;
var folder = Path.GetDirectoryName(library)!;
foreach (var dep in new[] {"SharpDX.dll", "SharpDX.Mathematics.dll"})
    Assembly.LoadFrom(Path.Combine(folder, dep));
var core = Assembly.LoadFrom(library);
Type Cw(string name) => core.GetType("CodeWalker.GameFiles." + name, true)!;
var init = Cw("GTA5Keys").GetMethods().Single(m => m.Name=="LoadFromPath" && m.GetParameters().Length is 2 or 3);
init.Invoke(null, init.GetParameters().Length==2 ? new object[]{root,null} : new object[] {root, false, null});
dynamic archive = Activator.CreateInstance(Cw("RpfFile"), Path.Combine(root,"x64v.rpf"), "x64v.rpf")!;
Action<string> quiet = _ => {};
Action<string> error = message => throw new InvalidDataException(message);
archive.ScanStructure(quiet, error);
var data = new Dictionary<string, long[]>();
foreach (dynamic sub in archive.Children)
{
    string name = sub.Name;
    if (name != "streamedpeds_mp.rpf" && name != "streamedpedprops.rpf") continue;
    if (!String.Equals(sub.Path, @"x64v.rpf\models\cdimages\" + name, StringComparison.OrdinalIgnoreCase)) continue;
    foreach (dynamic entry in sub.AllEntries)
    {
        if (!Cw("RpfResourceFileEntry").IsInstanceOfType(entry) || entry.IsEncrypted) continue;
        string rel = ((string)entry.Path).Substring(((string)sub.Path).Length + 1).Replace('\\','/').ToLowerInvariant();
        if (!System.Text.RegularExpressions.Regex.IsMatch(rel, @"^mp_[mf]_freemode_01(\.(yft|ymt)|(_p)?/[a-z0-9_]+\.(ydd|ytd))$")) continue;
        data.Add(rel, new long[] {checked((long)sub.StartPos + (long)entry.FileOffset * 512), entry.FileSize,
            (uint)entry.SystemFlags.Value,(uint)entry.GraphicsFlags.Value});
    }
}
if (data.Count == 0) return 3;
Console.Write(JsonSerializer.Serialize(data));
return 0;
} catch (Exception e) {
    Console.Error.WriteLine(e.GetBaseException().Message);
    return 4;
}
