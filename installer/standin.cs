using System;
using System.IO;
using System.Reflection;
using System.Threading;

[assembly: AssemblyVersion(StandIn.Version + ".0")]
[assembly: AssemblyFileVersion(StandIn.Version + ".0")]

static partial class StandIn
{
    static int Main(string[] told)
    {
        var kept = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "simpleharness-tests");
        Directory.CreateDirectory(kept);
        if (told.Length == 0)
        {
            File.WriteAllText(Path.Combine(kept, "opened"), Build + " in " + AppDomain.CurrentDomain.BaseDirectory);
            return 0;
        }
        File.WriteAllText(Path.Combine(kept, "works"), Build);
        for (var i = 0; i < 3000 && !File.Exists(Path.Combine(kept, "stop")); i++) Thread.Sleep(100);
        File.WriteAllText(Path.Combine(kept, "ended by itself"), Build);
        return 0;
    }
}
