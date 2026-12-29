# Input check: launches the arena, injects relative mouse deltas with SendInput
# (the same sink aimforge-core uses) and verifies that the view matrix in
# memory turns by dx*0.0022 / -dy*0.0022, that the cursor is recentred, and
# that ESC closes the window before --auto-exit-ms.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\aimforge-arena.exe'),
    [int]$SlotViewRva = 0x295B8
)
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class ArenaInput {
    [StructLayout(LayoutKind.Sequential)] struct POINT { public int X, Y; }

    [DllImport("user32.dll", EntryPoint = "SendInput", SetLastError = true)] static extern uint SendInputRaw(uint n, byte[] inputs, int size);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out POINT p);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint a, bool i, int pid);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool ReadProcessMemory(IntPtr h, long addr, byte[] buf, int size, out IntPtr read);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);

    static void Mouse(int dx, int dy) {
        // INPUT on x64 = 40 bytes: type(4) + pad(4) + MOUSEINPUT union member:
        // dx @8, dy @12, mouseData @16, dwFlags @20, time @24, dwExtraInfo @32.
        var inp = new byte[40];
        BitConverter.GetBytes((uint)0).CopyTo(inp, 0);        // INPUT_MOUSE
        BitConverter.GetBytes(dx).CopyTo(inp, 8);
        BitConverter.GetBytes(dy).CopyTo(inp, 12);
        BitConverter.GetBytes((uint)0x0001).CopyTo(inp, 20);  // MOUSEEVENTF_MOVE
        if (SendInputRaw(1, inp, 40) != 1) throw new Exception("SendInput mouse failed " + Marshal.GetLastWin32Error());
    }
    static void Key(ushort vk) {
        // KEYBDINPUT: wVk @8, wScan @10, dwFlags @12.
        var inp = new byte[40];
        BitConverter.GetBytes((uint)1).CopyTo(inp, 0);        // INPUT_KEYBOARD
        BitConverter.GetBytes(vk).CopyTo(inp, 8);
        if (SendInputRaw(1, inp, 40) != 1) throw new Exception("SendInput key failed " + Marshal.GetLastWin32Error());
    }

    static float F(byte[] b, int i) { return BitConverter.ToSingle(b, i); }
    // `slotAddr` is the AFVIEW01 slot (magic + pad + pointer at +16); the
    // matrix itself lives at the pointer.
    static double[] View(IntPtr h, long slotAddr) {
        var slot = new byte[24]; IntPtr got;
        if (!ReadProcessMemory(h, slotAddr, slot, 24, out got) || got.ToInt64() != 24) throw new Exception("read view slot failed");
        if (Encoding.ASCII.GetString(slot, 0, 8) != "AFVIEW01") throw new Exception("AFVIEW01 slot magic mismatch: " + Encoding.ASCII.GetString(slot, 0, 8));
        long viewAddr = (long)BitConverter.ToUInt64(slot, 16);
        var b = new byte[64];
        if (!ReadProcessMemory(h, viewAddr, b, 64, out got) || got.ToInt64() != 64) throw new Exception("read view matrix failed");
        var v = new double[16];
        for (int i = 0; i < 16; i++) v[i] = F(b, i * 4);
        return v;
    }
    static string Fmt(double[] v) {
        return "yaw=" + Math.Atan2(-v[2], v[0]).ToString("F4") + " pitch=" + Math.Asin(Math.Max(-1, Math.Min(1, v[13]))).ToString("F4");
    }

    public static string Run(string exe, int slotViewRva, string capturePath) {
        var log = new StringBuilder();
        var psi = new ProcessStartInfo(exe, "--auto-exit-ms 5000 --capture \"" + capturePath + "\"");
        psi.UseShellExecute = false; psi.RedirectStandardOutput = true; psi.RedirectStandardError = true; psi.CreateNoWindow = true;
        using (var proc = Process.Start(psi)) {
            string ready = proc.StandardOutput.ReadLine();
            log.AppendLine("ready='" + ready + "'");
            long baseAddr = proc.MainModule.BaseAddress.ToInt64();
            var h = OpenProcess(0x410, false, proc.Id);
            Thread.Sleep(250);
            uint fgPid; IntPtr fg = GetForegroundWindow(); GetWindowThreadProcessId(fg, out fgPid);
            log.AppendLine("foreground pid=" + fgPid + " arena pid=" + proc.Id + " foregroundIsArena=" + (fgPid == (uint)proc.Id));
            POINT p0; GetCursorPos(out p0);
            double[] v0 = View(h, baseAddr + slotViewRva);
            log.AppendLine("initial  " + Fmt(v0) + " cursor=(" + p0.X + "," + p0.Y + ") raw r0=[" + v0[0].ToString("R") + "," + v0[1].ToString("R") + "," + v0[2].ToString("R") + "," + v0[3].ToString("R") + "] r3=[" + v0[12].ToString("R") + "," + v0[13].ToString("R") + "," + v0[14].ToString("R") + "," + v0[15].ToString("R") + "]");
            if (Math.Abs(v0[0] - 1.0) > 1e-3 || Math.Abs(v0[13]) > 1e-3) return "FAIL: view is not identity at start\n" + log;

            // SendInput relative move: mouse right 80 px, down 40 px.
            // Expected: yaw += 80*0.0022 = +0.176, pitch -= 40*0.0022 = -0.088.
            Mouse(80, 40);
            Thread.Sleep(180);
            double[] v1 = View(h, baseAddr + slotViewRva);
            POINT p1; GetCursorPos(out p1);
            double yaw1 = Math.Atan2(-v1[2], v1[0]), pitch1 = Math.Asin(Math.Max(-1, Math.Min(1, v1[13])));
            log.AppendLine("after +80,+40  " + Fmt(v1) + " cursor=(" + p1.X + "," + p1.Y + ")");
            bool okYaw = Math.Abs(yaw1 - 0.176) < 0.012;      // +-1 px of quantisation
            bool okPitch = Math.Abs(pitch1 - (-0.088)) < 0.012;
            bool recentred = Math.Abs(p1.X - 960) <= 2 && Math.Abs(p1.Y - 540) <= 2;
            log.AppendLine("  yaw+0.176? " + okYaw + "  pitch-0.088? " + okPitch + "  cursorRecentred? " + recentred);
            if (!okYaw || !okPitch || !recentred) { CloseHandle(h); return "FAIL: mouse look mismatch\n" + log; }

            // Negative delta brings the camera back to the start.
            Mouse(-80, -40);
            Thread.Sleep(180);
            double[] v2 = View(h, baseAddr + slotViewRva);
            log.AppendLine("after -80,-40  " + Fmt(v2));
            if (Math.Abs(v2[0] - 1.0) > 0.012 || Math.Abs(v2[13]) > 0.012) { CloseHandle(h); return "FAIL: view did not return to identity\n" + log; }

            // Turn the camera away and keep it turned: the capture written at
            // exit shows the rotated view (yaw +0.33 rad, pitch -0.11 rad).
            Mouse(150, 50);
            Thread.Sleep(220);
            double[] v3 = View(h, baseAddr + slotViewRva);
            double yaw3 = Math.Atan2(-v3[2], v3[0]), pitch3 = Math.Asin(Math.Max(-1, Math.Min(1, v3[13])));
            log.AppendLine("after +150,+50 (kept)  " + Fmt(v3));
            if (Math.Abs(yaw3 - 0.33) > 0.015 || Math.Abs(pitch3 - (-0.11)) > 0.015) { CloseHandle(h); return "FAIL: turned view mismatch\n" + log; }

            // ESC must close the window long before the 5000 ms auto exit.
            var sw = Stopwatch.StartNew();
            Key(0x1B);
            bool exited = proc.WaitForExit(1200);
            log.AppendLine("ESC -> exited=" + exited + " after " + sw.ElapsedMilliseconds + " ms, exitCode=" + (exited ? proc.ExitCode.ToString() : "running"));
            CloseHandle(h);
            if (!exited) { try { proc.Kill(); } catch { } return "FAIL: ESC did not close the arena\n" + log; }
            if (proc.ExitCode != 0) return "FAIL: exit code " + proc.ExitCode + "\n" + log;
            log.AppendLine("PASS: SendInput relative mouse turns yaw += dx*0.0022 and pitch -= dy*0.0022, cursor recentred, ESC closes");
            return "PASS\n" + log;
        }
    }
}
'@
[ArenaInput]::Run($Exe, $SlotViewRva, (Join-Path $PSScriptRoot 'frame_turned.bmp'))
