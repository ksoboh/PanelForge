// PanelForge LHM helper: a hidden child process that reads sensors with
// LibreHardwareMonitorLib (MPL-2.0, https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)
// and writes one JSON line per interval to stdout. Exits when stdin closes (parent gone).
// stdin line "pause" stops reading sensors (screen off), "resume" starts again.
// Args: <interval_ms> <groups: cpu,gpu,memory,motherboard,storage,network>
// Built with the C# 5 compiler that ships with .NET Framework 4.8 (see build.ps1).
using System;
using System.Globalization;
using System.Text;
using System.Threading;
using LibreHardwareMonitor.Hardware;

static class Program
{
    static volatile bool paused;

    static void Main(string[] args)
    {
        int interval = args.Length > 0 ? int.Parse(args[0], CultureInfo.InvariantCulture) : 1000;
        string g = args.Length > 1 ? args[1] : "cpu,gpu,memory,motherboard,storage,network";
        var t = new Thread(() =>
        {
            string line;
            while ((line = Console.In.ReadLine()) != null)
            {
                // EndsWith: some writers put a BOM first, which stdin's OEM codepage garbles
                line = line.Trim();
                if (line.EndsWith("pause")) paused = true;
                else if (line.EndsWith("resume")) paused = false;
            }
            Environment.Exit(0);
        });
        t.IsBackground = true;
        t.Start();

        var c = new Computer
        {
            IsCpuEnabled = g.Contains("cpu"),
            IsGpuEnabled = g.Contains("gpu"),
            IsMemoryEnabled = g.Contains("memory"),
            IsMotherboardEnabled = g.Contains("motherboard"),
            IsStorageEnabled = g.Contains("storage"),
            IsNetworkEnabled = g.Contains("network"),
        };
        var sw = System.Diagnostics.Stopwatch.StartNew();
        c.Open();
        Console.Error.WriteLine("Open() took " + sw.ElapsedMilliseconds + " ms, groups " + g);
        var stdout = Console.Out;
        int loops = 0;
        while (true)
        {
            if (paused) { Thread.Sleep(250); continue; }
            var started = Environment.TickCount;
            var sb = new StringBuilder("{\"hw\":[", 32768);
            var sensors = new StringBuilder();
            bool firstHw = true;
            foreach (var h in c.Hardware) Emit(h, null, sb, sensors, ref firstHw);
            sb.Append("],\"s\":[").Append(sensors).Append("]}");
            stdout.WriteLine(sb.ToString());
            stdout.Flush();
            // Startup garbage (driver/SMBus probing) is large; drop it once, then trim the working set.
            if (++loops == 2) { GC.Collect(); GC.WaitForPendingFinalizers(); GC.Collect(); SetProcessWorkingSetSize(System.Diagnostics.Process.GetCurrentProcess().Handle, (IntPtr)(-1), (IntPtr)(-1)); }
            int wait = interval - (Environment.TickCount - started);
            if (wait > 0) Thread.Sleep(wait);
        }
    }

    static void Emit(IHardware h, IHardware parent, StringBuilder hw, StringBuilder s, ref bool firstHw)
    {
        h.Update();
        if (!firstHw) hw.Append(',');
        firstHw = false;
        hw.Append("{\"id\":").Append(Q(h.Identifier.ToString()))
          .Append(",\"type\":").Append(Q(h.HardwareType.ToString()))
          .Append(",\"name\":").Append(Q(h.Name))
          .Append(",\"parent\":").Append(Q(parent == null ? "" : parent.Identifier.ToString())).Append('}');
        foreach (var sub in h.SubHardware) Emit(sub, h, hw, s, ref firstHw);
        foreach (var x in h.Sensors)
        {
            // LHM keeps 24 h of history per sensor by default (ValuesTimeWindow): that was the
            // helper's steady RAM growth. We only need the current value.
            if (x.ValuesTimeWindow != TimeSpan.Zero) x.ValuesTimeWindow = TimeSpan.Zero;
            if (!x.Value.HasValue || float.IsNaN(x.Value.Value)) continue;
            if (s.Length > 0) s.Append(',');
            s.Append("{\"id\":").Append(Q(x.Identifier.ToString()))
             .Append(",\"name\":").Append(Q(x.Name))
             .Append(",\"type\":").Append(Q(x.SensorType.ToString()))
             .Append(",\"hw\":").Append(Q(h.Identifier.ToString()))
             .Append(",\"v\":").Append(x.Value.Value.ToString("R", CultureInfo.InvariantCulture)).Append('}');
        }
    }

    [System.Runtime.InteropServices.DllImport("kernel32.dll")]
    static extern bool SetProcessWorkingSetSize(IntPtr process, IntPtr min, IntPtr max);

    static string Q(string v)
    {
        var b = new StringBuilder("\"");
        foreach (char ch in v ?? "")
        {
            if (ch == '"' || ch == '\\') b.Append('\\').Append(ch);
            else if (ch < 0x20) b.Append("\\u").Append(((int)ch).ToString("x4"));
            else b.Append(ch);
        }
        return b.Append('"').ToString();
    }
}
