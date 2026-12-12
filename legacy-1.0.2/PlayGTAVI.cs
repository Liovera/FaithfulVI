// PlayGTAVI.exe: replaces "Play GTA VI.bat". Starts discord_presence.ps1 -Launch (opens VODKA) from its own folder,
// with no console window. Built by build.ps1 into the game folder, and embedded in the setup.
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;

[assembly: AssemblyTitle("Grand Theft Auto VI (Liovera GTA VI Launcher)")]
[assembly: AssemblyProduct("Liovera GTA VI Launcher")]
[assembly: AssemblyCompany("Liovera")]
[assembly: AssemblyCopyright("© 2026 Liovera")]
[assembly: AssemblyVersion("1.0.2.0")]
[assembly: AssemblyFileVersion("1.0.2.0")]
[assembly: AssemblyInformationalVersion("1.0.2")]

static class PlayGTAVI
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int MessageBox(IntPtr h, string text, string caption, uint type);

    static int Main()
    {
        bool tr = System.Globalization.CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "tr";
        // VODKA runs the game inside vodka.exe, so any vodka.exe means the game is up
        if (Process.GetProcessesByName("vodka").Length > 0)
        {
            MessageBox(IntPtr.Zero, tr ? "Grand Theft Auto VI zaten çalışıyor." : "Grand Theft Auto VI is already running.", "Grand Theft Auto VI", 0x40);
            return 1;
        }
        string script = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "discord_presence.ps1");
        if (!File.Exists(script))
        {
            MessageBox(IntPtr.Zero, tr
                ? "PlayGTAVI.exe'nin yanında discord_presence.ps1 bulunamadı.\nLiovera GTA VI Launcher kurulumunu yeniden çalıştırın."
                : "discord_presence.ps1 is missing next to PlayGTAVI.exe.\nRun the Liovera GTA VI Launcher setup again.", "Grand Theft Auto VI", 0x10);
            return 1;
        }
        Process.Start(new ProcessStartInfo(
            Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"),
            "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File \"" + script + "\" -Launch")
        { UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = AppDomain.CurrentDomain.BaseDirectory });
        return 0;
    }
}
