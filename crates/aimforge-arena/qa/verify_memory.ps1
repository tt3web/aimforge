# End-to-end check of the arena memory contract, from OUTSIDE the arena process:
# launches the release exe, reads its memory with ReadProcessMemory (the same
# way aimforge-core does), validates the AOB slots / entity list / bones / view
# matrix, projects the head bones with the engine's 60-degree formula, then
# checks that the captured frame really has an amber helmet at each projected
# head position. Writes qa/frame2.bmp and prints a PASS/FAIL report.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\aimforge-arena.exe'),
    [int]$RunMs = 4000,
    [int]$SlotEntityRva = 0x29588,
    [int]$SlotLocalRva = 0x295A0,
    [int]$SlotViewRva = 0x295B8
)
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class ArenaVerify {
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool ReadProcessMemory(IntPtr h, long address, byte[] buffer, int size, out IntPtr read);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr h);

    const uint PROCESS_VM_READ = 0x0010;
    const uint PROCESS_QUERY_INFORMATION = 0x0400;

    // The arena publishes bones and the view every frame without a lock; a
    // reader can land between two bone writes (exactly like aimforge-core).
    // Such a snapshot is simply retried.
    class Torn : Exception { public Torn(string m) : base(m) { } }

    static long baseAddr;
    static IntPtr handle;

    static byte[] Read(long address, int size) {
        var buf = new byte[size];
        IntPtr got;
        if (!ReadProcessMemory(handle, address, buf, size, out got) || got.ToInt64() != size)
            throw new Exception("ReadProcessMemory failed at 0x" + address.ToString("X") + " err=" + Marshal.GetLastWin32Error());
        return buf;
    }
    static int I32(byte[] b, int at) { return BitConverter.ToInt32(b, at); }
    static ulong U64(byte[] b, int at) { return BitConverter.ToUInt64(b, at); }
    static float F32(byte[] b, int at) { return BitConverter.ToSingle(b, at); }
    static string Ascii(byte[] b, int at, int n) { return Encoding.ASCII.GetString(b, at, n); }

    // Engine projection: view-only matrix, vertical FOV 60, 1920x1080.
    static double[] Project(double[] view, double x, double y, double z) {
        double cx = view[0] * x + view[1] * y + view[2] * z + view[3];
        double cy = view[4] * x + view[5] * y + view[6] * z + view[7];
        double depth = view[12] * x + view[13] * y + view[14] * z + view[15];
        if (depth <= 0.001) return null;
        double focal = (1080.0 / 2.0) / Math.Tan(30.0 * Math.PI / 180.0);
        return new double[] { 960.0 + (cx / depth) * focal, 540.0 - (cy / depth) * focal, depth };
    }
    static bool InQuad(double px, double py, double[] q) {
        bool inside = false;
        for (int i = 0, j = 3; i < 4; j = i++) {
            double xi = q[i * 2], yi = q[i * 2 + 1], xj = q[j * 2], yj = q[j * 2 + 1];
            bool cross = ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi);
            if (cross) inside = !inside;
        }
        return inside;
    }

    public static string Run(string exe, int runMs, int slotEntityRva, int slotLocalRva, int slotViewRva, string bmpPath) {
        var log = new StringBuilder();
        var psi = new ProcessStartInfo(exe, "--auto-exit-ms " + runMs + " --capture \"" + bmpPath + "\"");
        psi.UseShellExecute = false;
        psi.RedirectStandardOutput = true;
        psi.RedirectStandardError = true;
        psi.CreateNoWindow = true;
        var sw = Stopwatch.StartNew();
        using (var proc = Process.Start(psi)) {
            string readyLine = null;
            var stdout = new StringBuilder();
            var stderr = new StringBuilder();
            proc.OutputDataReceived += (s, e) => { if (e.Data != null) { lock (stdout) { stdout.AppendLine(e.Data); if (e.Data.Contains("ready")) readyLine = e.Data; } } };
            proc.ErrorDataReceived += (s, e) => { if (e.Data != null) { lock (stderr) stderr.AppendLine(e.Data); } };
            proc.BeginOutputReadLine();
            proc.BeginErrorReadLine();

            while (readyLine == null && !proc.HasExited && sw.ElapsedMilliseconds < 3000) Thread.Sleep(10);
            if (readyLine == null) return "FAIL: no ready line (stdout: " + stdout + " stderr: " + stderr + ")";
            log.AppendLine("ready line: '" + readyLine + "' after " + sw.ElapsedMilliseconds + " ms");

            baseAddr = proc.MainModule.BaseAddress.ToInt64();
            handle = OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, false, proc.Id);
            if (handle == IntPtr.Zero) return "FAIL: OpenProcess err=" + Marshal.GetLastWin32Error();
            log.AppendLine("process pid=" + proc.Id + " base=0x" + baseAddr.ToString("X"));

            // --- 1. AOB slots (magic + pointer at +16) ---
            long entPtr = 0, locPtr = 0, viewPtr = 0;
            string[] names = { "AFELIST1", "AFLOCAL1", "AFVIEW01" };
            int[] rvas = { slotEntityRva, slotLocalRva, slotViewRva };
            long[] ptrs = new long[3];
            for (int i = 0; i < 3; i++) {
                var slot = Read(baseAddr + rvas[i], 24);
                string magic = Ascii(slot, 0, 8);
                ulong ptr = U64(slot, 16);
                string pad = BitConverter.ToString(slot, 8, 8);
                log.AppendLine("slot " + magic + " @ rva 0x" + rvas[i].ToString("X") + " pad=" + pad + " ptr=0x" + ptr.ToString("X") + " (rva 0x" + (ptr - (ulong)baseAddr).ToString("X") + ")");
                if (magic != names[i]) return "FAIL: slot " + i + " magic " + magic;
                if (pad != "00-00-00-00-00-00-00-00") return "FAIL: slot " + i + " pad not zero";
                if (ptr <= (ulong)baseAddr || ptr > (ulong)baseAddr + 0x200000) return "FAIL: slot " + i + " ptr out of module range";
                ptrs[i] = (long)ptr;
            }
            entPtr = ptrs[0]; locPtr = ptrs[1]; viewPtr = ptrs[2];

            // --- 2. poll the scene until the process exits; keep the last good snapshot ---
            var lastHeads = new List<double[]>();
            double[] lastView = null;
            bool lastOk = false;
            int polls = 0, bad = 0, torn = 0;
            while (!proc.HasExited) {
                try {
                    polls++;
                    var local = Read(locPtr, 64);
                    if (I32(local, 0) != 100 || I32(local, 4) != 2 || local[8] != 1) throw new Exception("local player mismatch");
                    var view = Read(viewPtr, 64);
                    var list = Read(entPtr, 8192);
                    var heads = new List<double[]>();
                    if ((ulong)(entPtr - baseAddr) > 0x200000UL) throw new Exception("entity slot pointer outside the module");
                    for (int e = 0; e < 10; e++) {
                        int b0 = e * 0x200;
                        if (I32(list, b0) != 100 || I32(list, b0 + 4) != 1 || list[b0 + 8] != 1) throw new Exception("entity " + e + " fields mismatch");
                        ulong bonePtr = U64(list, b0 + 16);
                        if (bonePtr <= (ulong)baseAddr || bonePtr > (ulong)baseAddr + 0x200000) throw new Exception("entity " + e + " bone pointer out of range 0x" + bonePtr.ToString("X"));
                        var bone6 = Read((long)bonePtr + 6 * 48, 48);
                        var bone15 = Read((long)bonePtr + 15 * 48, 48);
                        float hx = F32(bone6, 12), hy = F32(bone6, 28), hz = F32(bone6, 44);
                        float fx = F32(bone15, 12), fy = F32(bone15, 28), fz = F32(bone15, 44);
                        if (Math.Abs(hx - fx) > 0.5 || Math.Abs(hz - fz) > 0.5 || Math.Abs((hy - fy) - 135.0) > 0.5)
                            throw new Torn("entity " + e + " bones 6/15 changed between reads (frame boundary)");
                        if (e < 8) {
                            if (hz < 500 || hz > 1400) throw new Exception("front entity " + e + " z=" + hz);
                            if (Math.Abs(hx) > 360.0 + 1e-3) throw new Exception("front entity " + e + " |x|=" + Math.Abs(hx));
                            if (hy < -30.0 + 40.0 - 1e-3 || hy > 30.0 + 40.0 + 1e-3) throw new Exception("front entity " + e + " head y=" + hy);
                        } else if (hz > 0) throw new Exception("behind entity " + e + " z=" + hz);
                        // engine projection (view-only, FOV 60, 1920x1080);
                        // F32 takes BYTE offsets: row0=0..15, row1=16..31, row3=48..63
                        float cx = F32(view, 0) * hx + F32(view, 4) * hy + F32(view, 8) * hz + F32(view, 12);
                        float cy = F32(view, 16) * hx + F32(view, 20) * hy + F32(view, 24) * hz + F32(view, 28);
                        float depth = F32(view, 48) * hx + F32(view, 52) * hy + F32(view, 56) * hz + F32(view, 60);
                        if (depth > 0.001f) {
                            double focal = (1080.0 / 2.0) / Math.Tan(30.0 * Math.PI / 180.0);
                            double sx = 960.0 + (cx / depth) * focal;
                            double sy = 540.0 - (cy / depth) * focal;
                            // {screen x, screen y, depth, focal, head radius px, entity, origin x/y/z}
                            heads.Add(new double[] { sx, sy, depth, focal, 20.0 * focal / depth, e, hx, hy - 40.0, hz });
                        }
                    }
                    lastView = new double[16];
                    for (int i = 0; i < 16; i++) lastView[i] = F32(view, i * 4);
                    lastHeads = heads;
                    lastOk = true;
                    // near the end, slow down so the last snapshot is as close
                    // as possible to the captured final frame
                    if (sw.ElapsedMilliseconds > runMs - 160) Thread.Sleep(8);
                } catch (Exception ex) {
                    if (ex is Torn) { torn++; Thread.Sleep(1); continue; }
                    bad++;
                    if (bad > 6) { CloseHandle(handle); return "FAIL: memory reads failing: " + ex.Message + "\n" + log; }
                    Thread.Sleep(10);
                }
            }
            proc.WaitForExit();
            CloseHandle(handle);
            log.AppendLine("polls=" + polls + " torn_retried=" + torn + " bad=" + bad + " exit=" + proc.ExitCode + " total_ms=" + sw.ElapsedMilliseconds + " stderr='" + stderr.ToString().Trim() + "'");
            if (proc.ExitCode != 0) return "FAIL: exit code " + proc.ExitCode + "\n" + log;
            if (!lastOk || lastHeads.Count != 8) return "FAIL: expected 8 projected heads, got " + lastHeads.Count + "\n" + log;
            log.AppendLine("view row0=[" + lastView[0].ToString("F3") + "," + lastView[1].ToString("F3") + "," + lastView[2].ToString("F3") + "] row1=[" + lastView[4].ToString("F3") + "," + lastView[5].ToString("F3") + "," + lastView[6].ToString("F3") + "] row3=[" + lastView[12].ToString("F3") + "," + lastView[13].ToString("F3") + "," + lastView[14].ToString("F3") + "]");
            if (Math.Abs(lastView[0] - 1.0) > 0.02 || Math.Abs(lastView[5] - 1.0) > 0.02 || Math.Abs(lastView[14] - 1.0) > 0.02)
                log.AppendLine("NOTE: view is not identity (yaw/pitch moved: " + lastView[0].ToString("F3") + "," + lastView[13].ToString("F3") + ")");

            // --- 3. pixel check on the captured frame ---
            if (!File.Exists(bmpPath)) return "FAIL: capture not written: " + bmpPath + "\n" + log;
            using (var bmp = new Bitmap(bmpPath)) {
                log.AppendLine("capture " + bmp.Width + "x" + bmp.Height);
                int amberHits = 0, occluded = 0;
                foreach (var h in lastHeads) {
                    double sx = h[0], sy = h[1], r = h[4];
                    int e = (int)h[5];
                    // Look for the amber helmet inside the projected head disc
                    // (+4 px for the sub-frame drift between snapshot and capture).
                    double reach = r + 4.0;
                    int rr = (int)Math.Ceiling(reach);
                    bool found = false; double best = 1e9;
                    for (int dy = -rr; dy <= rr && !found; dy++)
                        for (int dx = -rr; dx <= rr && !found; dx++) {
                            double dist = Math.Sqrt(dx * dx + dy * dy);
                            if (dist > reach) continue;
                            int x = (int)Math.Round(sx) + dx, y = (int)Math.Round(sy) + dy;
                            if (x < 0 || y < 0 || x >= bmp.Width || y >= bmp.Height) continue;
                            Color c = bmp.GetPixel(x, y);
                            bool amber = c.R > 200 && c.G > 140 && c.G < 230 && c.B < 160 && (c.R - c.B) > 80;
                            if (amber) { if (dist < best) best = dist; found = true; }
                        }
                    // A nearer target drawn on top may cover the head; that is
                    // correct painter's-order output, not a mismatch.
                    bool isOccluded = false;
                    if (!found) {
                        foreach (var o in lastHeads) {
                            if (o[2] >= h[2]) continue;
                            double ox = o[6], oy = o[7], oz = o[8];
                            double[] a = Project(lastView, ox - 30, oy + 29, oz);
                            double[] b = Project(lastView, ox + 30, oy + 29, oz);
                            double[] c2 = Project(lastView, ox + 23, oy - 10, oz);
                            double[] d = Project(lastView, ox - 23, oy - 10, oz);
                            if (a == null || b == null || c2 == null || d == null) continue;
                            var quad = new double[] { a[0], a[1], b[0], b[1], c2[0], c2[1], d[0], d[1] };
                            double hd = Math.Sqrt((sx - o[0]) * (sx - o[0]) + (sy - o[1]) * (sy - o[1]));
                            if (InQuad(sx, sy, quad) || hd <= o[4]) { isOccluded = true; break; }
                        }
                    }
                    if (found) amberHits++; else if (isOccluded) occluded++;
                    log.AppendLine("  entity " + e + " head=(" + sx.ToString("F1") + "," + sy.ToString("F1") + ") depth=" + h[2].ToString("F0") + " r=" + r.ToString("F1") +
                        (found ? " amberAt=" + best.ToString("F1") + "px" : (isOccluded ? " occluded by a nearer target (expected)" : " MISSING")));
                }
                if (amberHits + occluded != 8 || amberHits < 6)
                    return "FAIL: amber helmets found=" + amberHits + " occluded=" + occluded + " of 8 projected heads\n" + log;
                log.AppendLine("amber helmets found=" + amberHits + " occluded=" + occluded + " of 8 projected heads");
            }
            log.AppendLine("PASS: 3 slots, 10 entities (8 front + 2 behind), local player, bones 6=head(+40)/15=feet(-95), 60° projection, drawn helmets aligned with memory");
            return "PASS\n" + log;
        }
    }
}
'@

$out = [ArenaVerify]::Run($Exe, $RunMs, $SlotEntityRva, $SlotLocalRva, $SlotViewRva, (Join-Path $PSScriptRoot 'frame2.bmp'))
$out
