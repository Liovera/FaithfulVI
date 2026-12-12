// Liovera GTA VI Launcher setup: puts PlayGTAVI.exe + discord_presence.ps1 (Discord activity, window title/icon, tray)
// into the GTA VI game folder, and makes "Grand Theft Auto VI" shortcuts to PlayGTAVI.exe.
// Build: build.ps1. Files are embedded as resources. Per-user install, no admin needed.
// The uninstaller copy lives in %LOCALAPPDATA%\Programs\Liovera GTA VI Launcher, to keep the game folder clean.
// UI: WPF styled after Windows 11 Fluent (Mica backdrop, system accent colour, follows light/dark mode).
//   Setup.exe              install
//   Setup.exe /uninstall   remove (registered in Apps & features)
//   Setup.exe /test <dir>  headless install with <dir> as the game folder, shortcut there too, no registry
//   /tr or /en             force Turkish or English (default: the Windows display language)
using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

// Shown in the exe's Properties > Details; keep Version in sync with build.ps1
[assembly: AssemblyTitle("Liovera GTA VI Launcher Setup")]
[assembly: AssemblyProduct("Liovera GTA VI Launcher")]
[assembly: AssemblyCompany("Liovera")]
[assembly: AssemblyCopyright("© 2026 Liovera")]
[assembly: AssemblyVersion("1.0.2.0")]
[assembly: AssemblyFileVersion("1.0.2.0")]
[assembly: AssemblyInformationalVersion("1.0.2")]

static class Setup
{
    const string Product = "Liovera GTA VI Launcher";
    const string ShortcutName = "Grand Theft Auto VI";
    const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\GTAVI-VodkaLauncher";
    const string DefaultVodka = @"C:\Program Files\vodka-win64\vodka-launcher.exe";
    const string GameExe = "game_scarlett_master.exe";

    // English or Turkish, from the Windows display language; /tr or /en forces one
    static bool Tr = System.Globalization.CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "tr";
    static string T(string en, string tr) { return Tr ? tr : en; }
    // Paths in the game folder (resource name = file name); removed again by uninstall
    static readonly string[] Files = { "PlayGTAVI.exe", "discord_presence.ps1", @"mods\liovera_title.dll" };
    // VI_logo.ico (tray/window icon) is also written if missing, but never deleted: the game folder may have had it already

    static string UninstallerDir { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", Product); } }
    static string DesktopLnk { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), ShortcutName + ".lnk"); } }
    static string StartLnk { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), ShortcutName + ".lnk"); } }

    [STAThread]
    static int Main(string[] args)
    {
        if (args.Contains("/tr")) Tr = true;
        if (args.Contains("/en")) Tr = false;
        args = args.Where(a => a != "/tr" && a != "/en").ToArray();
        if (args.Length > 1 && args[0] == "/test")
        {
            try { DoInstall(args[1], DefaultVodka, new[] { Path.Combine(args[1], ShortcutName + ".lnk") }, false); return 0; }
            catch (Exception e) { File.WriteAllText(Path.Combine(args[1], "error.txt"), e.ToString()); return 1; }
        }
        bool uninstall = args.Length > 0 && args[0] == "/uninstall";
        new Application().Run(BuildWindow(uninstall));
        return 0;
    }

    // ---------- install / uninstall ----------

    static void Extract(string name, string path)
    {
        using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
        using (FileStream o = File.Create(path))
            s.CopyTo(o);
    }

    static void DoInstall(string gameDir, string vodka, string[] shortcuts, bool register)
    {
        Directory.CreateDirectory(Path.Combine(gameDir, "mods"));
        foreach (string f in Files) Extract(Path.GetFileName(f), Path.Combine(gameDir, f));
        string ico = Path.Combine(gameDir, "VI_logo.ico");
        if (!File.Exists(ico)) Extract("VI_logo.ico", ico);
        // Point the script at this PC's VODKA launcher
        string script = Path.Combine(gameDir, "discord_presence.ps1");
        // Keep the BOM: Windows PowerShell 5.1 reads BOM-less files as ANSI, which garbles the Turkish text
        File.WriteAllText(script, File.ReadAllText(script).Replace("'" + DefaultVodka + "'", "'" + vodka.Replace("'", "''") + "'"), new System.Text.UTF8Encoding(true));

        string play = Path.Combine(gameDir, "PlayGTAVI.exe");
        foreach (string lnk in shortcuts)
        {
            dynamic sh = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            dynamic s = sh.CreateShortcut(lnk);
            s.TargetPath = play;
            s.WorkingDirectory = gameDir;
            s.IconLocation = play + ",0";
            s.Description = ShortcutName;  // hover text on the desktop / Start menu
            s.Save();
        }

        if (register)
        {
            Directory.CreateDirectory(UninstallerDir);
            string exe = Path.Combine(UninstallerDir, "Setup.exe");
            if (!string.Equals(Assembly.GetExecutingAssembly().Location, exe, StringComparison.OrdinalIgnoreCase))
                File.Copy(Assembly.GetExecutingAssembly().Location, exe, true);
            using (RegistryKey k = Registry.CurrentUser.CreateSubKey(UninstallKey))
            {
                k.SetValue("DisplayName", ShortcutName);  // matches the shortcuts: "Grand Theft Auto VI" in Apps & features
                k.SetValue("DisplayVersion", Assembly.GetExecutingAssembly().GetCustomAttribute<AssemblyInformationalVersionAttribute>().InformationalVersion);
                k.SetValue("DisplayIcon", play);
                k.SetValue("InstallLocation", gameDir);
                k.SetValue("UninstallString", "\"" + exe + "\" /uninstall");
                k.SetValue("Publisher", "Liovera");
                k.SetValue("NoModify", 1); k.SetValue("NoRepair", 1);
            }
        }
    }

    static void DoUninstall()
    {
        string gameDir = Registry.GetValue(@"HKEY_CURRENT_USER\" + UninstallKey, "InstallLocation", null) as string;
        if (gameDir != null)
        {
            string play = Path.Combine(gameDir, "PlayGTAVI.exe");
            foreach (string lnk in new[] { DesktopLnk, StartLnk })
                if (File.Exists(lnk) && ShortcutTarget(lnk).Equals(play, StringComparison.OrdinalIgnoreCase)) File.Delete(lnk);  // leave shortcuts the user repointed
            foreach (string f in Files) File.Delete(Path.Combine(gameDir, f));
            string mods = Path.Combine(gameDir, "mods");
            if (Directory.Exists(mods) && !Directory.EnumerateFileSystemEntries(mods).Any()) Directory.Delete(mods);
        }
        // The launch script also copies the title mod into VODKA's own mods folder (VODKA 0.7.0+)
        string runner = VodkaSetting("larpExe");
        if (runner != null && Directory.Exists(Path.Combine(Path.GetDirectoryName(runner), "mods")))
            foreach (string f in new[] { "liovera_title.dll", "liovera_title.dll.disabled" })
                File.Delete(Path.Combine(Path.GetDirectoryName(runner), "mods", f));
        Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false);
        // Setup.exe can't delete itself while running: cmd removes it and its folder after we exit
        System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("cmd.exe",
            "/c timeout /t 2 /nobreak >nul & rd /s /q \"" + UninstallerDir + "\"") { WindowStyle = System.Diagnostics.ProcessWindowStyle.Hidden, CreateNoWindow = true });
    }

    static string ShortcutTarget(string lnk)
    {
        dynamic sh = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
        return (string)sh.CreateShortcut(lnk).TargetPath;
    }

    // A path from VODKA's launcher settings ("gameDir", "larpExe"), or null
    static string VodkaSetting(string key)
    {
        try
        {
            string cfg = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), @"app.skuza.vodka\launcher-config.json");
            var m = System.Text.RegularExpressions.Regex.Match(File.ReadAllText(cfg), "\"" + key + "\"\\s*:\\s*\"((?:[^\"\\\\]|\\\\.)*)\"");
            return m.Success && m.Groups[1].Length > 0 ? System.Text.RegularExpressions.Regex.Unescape(m.Groups[1].Value) : null;
        }
        catch (IOException) { return null; }
    }

    // The game folder VODKA is set up with, if it still holds the game
    static string FindGameDir()
    {
        string dir = VodkaSetting("gameDir");
        return dir != null && File.Exists(Path.Combine(dir, GameExe)) ? dir : null;
    }

    // ---------- Fluent UI ----------

    const string Xaml = @"
<Window xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml'
        Title='$T_TITLE$' Width='560' SizeToContent='Height' ResizeMode='NoResize' WindowStartupLocation='CenterScreen'
        Background='$BG$' Foreground='$FG$' FontFamily='Segoe UI Variable Text, Segoe UI' FontSize='14'
        UseLayoutRounding='True' TextOptions.TextFormattingMode='Display'>
  <Window.Resources>
    <Style x:Key='Btn' TargetType='Button'>
      <Setter Property='Background' Value='$CTRL$'/><Setter Property='BorderBrush' Value='$STROKE$'/><Setter Property='Foreground' Value='$FG$'/>
      <Setter Property='Padding' Value='20,6'/><Setter Property='MinWidth' Value='110'/><Setter Property='MinHeight' Value='32'/>
      <Setter Property='Template'><Setter.Value><ControlTemplate TargetType='Button'>
        <Border x:Name='b' Background='{TemplateBinding Background}' BorderBrush='{TemplateBinding BorderBrush}' BorderThickness='1' CornerRadius='4' Padding='{TemplateBinding Padding}'>
          <ContentPresenter HorizontalAlignment='Center' VerticalAlignment='Center'/></Border>
        <ControlTemplate.Triggers>
          <Trigger Property='IsMouseOver' Value='True'><Setter TargetName='b' Property='Opacity' Value='0.88'/></Trigger>
          <Trigger Property='IsPressed' Value='True'><Setter TargetName='b' Property='Opacity' Value='0.72'/></Trigger>
          <Trigger Property='IsEnabled' Value='False'><Setter TargetName='b' Property='Opacity' Value='0.4'/></Trigger>
        </ControlTemplate.Triggers></ControlTemplate></Setter.Value></Setter>
    </Style>
    <Style x:Key='Accent' TargetType='Button' BasedOn='{StaticResource Btn}'>
      <Setter Property='Background' Value='$ACCENT$'/><Setter Property='BorderBrush' Value='$ACCENT$'/><Setter Property='Foreground' Value='$ONACCENT$'/>
    </Style>
    <Style TargetType='CheckBox'>
      <Setter Property='Foreground' Value='$FG$'/><Setter Property='Margin' Value='0,6'/>
      <Setter Property='Template'><Setter.Value><ControlTemplate TargetType='CheckBox'>
        <StackPanel Orientation='Horizontal' Background='Transparent'>
          <Border x:Name='box' Width='20' Height='20' CornerRadius='4' BorderThickness='1' BorderBrush='$STROKE2$' Background='$CTRL$'>
            <TextBlock x:Name='mark' Text='&#xE73E;' FontFamily='Segoe Fluent Icons, Segoe MDL2 Assets' FontSize='12' Foreground='$ONACCENT$'
                       HorizontalAlignment='Center' VerticalAlignment='Center' Visibility='Collapsed'/></Border>
          <ContentPresenter Margin='12,0,0,0' VerticalAlignment='Center'/></StackPanel>
        <ControlTemplate.Triggers>
          <Trigger Property='IsChecked' Value='True'>
            <Setter TargetName='box' Property='Background' Value='$ACCENT$'/><Setter TargetName='box' Property='BorderBrush' Value='$ACCENT$'/>
            <Setter TargetName='mark' Property='Visibility' Value='Visible'/></Trigger>
          <Trigger Property='IsMouseOver' Value='True'><Setter TargetName='box' Property='Opacity' Value='0.85'/></Trigger>
        </ControlTemplate.Triggers></ControlTemplate></Setter.Value></Setter>
    </Style>
    <Style x:Key='Card' TargetType='Border'>
      <Setter Property='Background' Value='$CARD$'/><Setter Property='BorderBrush' Value='$STROKE$'/><Setter Property='BorderThickness' Value='1'/>
      <Setter Property='CornerRadius' Value='8'/><Setter Property='Padding' Value='16,12'/><Setter Property='Margin' Value='0,0,0,12'/>
    </Style>
    <Style x:Key='Caption' TargetType='TextBlock'><Setter Property='FontSize' Value='12'/><Setter Property='Foreground' Value='$FG2$'/></Style>
  </Window.Resources>

  <StackPanel Margin='32,28,32,24'>
    <StackPanel Orientation='Horizontal' Margin='0,0,0,24'>
      <Image x:Name='Logo' Width='64' Height='64' RenderOptions.BitmapScalingMode='HighQuality'/>
      <StackPanel Margin='16,0,0,0' VerticalAlignment='Center' MaxWidth='400'>
        <TextBlock x:Name='Heading' FontFamily='Segoe UI Variable Display, Segoe UI' FontSize='26' FontWeight='SemiBold'/>
        <TextBlock x:Name='Sub' Foreground='$FG2$' TextWrapping='Wrap' Margin='0,2,0,0'/>
      </StackPanel>
    </StackPanel>

    <StackPanel x:Name='InstallPage'>
      <Border Style='{StaticResource Card}'>
        <StackPanel>
          <Grid Margin='0,0,0,12'>
            <Grid.ColumnDefinitions><ColumnDefinition/><ColumnDefinition Width='Auto'/></Grid.ColumnDefinitions>
            <StackPanel VerticalAlignment='Center'>
              <TextBlock Text='$T_GAMEDIR$' Style='{StaticResource Caption}'/>
              <TextBlock x:Name='DirText' TextTrimming='CharacterEllipsis' Margin='0,2,12,0'/>
            </StackPanel>
            <Button x:Name='BrowseGame' Grid.Column='1' Style='{StaticResource Btn}' Content='$T_BROWSE$' MinWidth='90' Padding='14,5'/>
          </Grid>
          <Border Height='1' Background='$STROKE$' Margin='-16,0,-16,12'/>
          <Grid>
            <Grid.ColumnDefinitions><ColumnDefinition/><ColumnDefinition Width='Auto'/></Grid.ColumnDefinitions>
            <StackPanel VerticalAlignment='Center'>
              <TextBlock Text='$T_VODKA$' Style='{StaticResource Caption}'/>
              <TextBlock x:Name='VodkaText' TextTrimming='CharacterEllipsis' Margin='0,2,12,0'/>
            </StackPanel>
            <Button x:Name='Browse' Grid.Column='1' Style='{StaticResource Btn}' Content='$T_BROWSE$' MinWidth='90' Padding='14,5'/>
          </Grid>
        </StackPanel>
      </Border>
      <Border Style='{StaticResource Card}'>
        <StackPanel>
          <CheckBox x:Name='Desk' Content='$T_DESK$' IsChecked='True'/>
          <CheckBox x:Name='Start' Content='$T_START$' IsChecked='True'/>
        </StackPanel>
      </Border>
    </StackPanel>

    <Border x:Name='MsgCard' Style='{StaticResource Card}' Visibility='Collapsed'>
      <StackPanel Orientation='Horizontal'>
        <TextBlock x:Name='MsgIcon' FontFamily='Segoe Fluent Icons, Segoe MDL2 Assets' FontSize='20' Foreground='$ACCENT$' VerticalAlignment='Top' Margin='0,1,14,0'/>
        <TextBlock x:Name='MsgText' TextWrapping='Wrap' MaxWidth='420'/>
      </StackPanel>
    </Border>

    <Border x:Name='ErrCard' Style='{StaticResource Card}' Background='$ERRBG$' Visibility='Collapsed'>
      <StackPanel Orientation='Horizontal'>
        <TextBlock Text='&#xEA39;' FontFamily='Segoe Fluent Icons, Segoe MDL2 Assets' FontSize='16' Foreground='$ERR$' Margin='0,2,12,0'/>
        <TextBlock x:Name='ErrText' TextWrapping='Wrap' MaxWidth='420'/>
      </StackPanel>
    </Border>

    <StackPanel Orientation='Horizontal' HorizontalAlignment='Right' Margin='0,12,0,0'>
      <Button x:Name='Primary' Style='{StaticResource Accent}' IsDefault='True'/>
      <Button x:Name='Secondary' Style='{StaticResource Btn}' IsCancel='True' Content='$T_CANCEL$' Margin='8,0,0,0'/>
    </StackPanel>
  </StackPanel>
</Window>";

    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h, int attr, ref int val, int size);
    [DllImport("dwmapi.dll")] static extern int DwmExtendFrameIntoClientArea(IntPtr h, ref Margins m);
    struct Margins { public int L, R, T, B; }

    static Window BuildWindow(bool uninstall)
    {
        bool dark = (int)(Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 1) ?? 1) == 0;
        Color accent = SystemAccent(dark);
        Func<Color, string> hex = c => c.ToString();
        string x = Xaml
            .Replace("$BG$", dark ? "#202020" : "#F3F3F3")
            .Replace("$FG$", dark ? "#FFFFFF" : "#E4000000")
            .Replace("$FG2$", dark ? "#C5FFFFFF" : "#9E000000")
            .Replace("$CARD$", dark ? "#0DFFFFFF" : "#B3FFFFFF")
            .Replace("$CTRL$", dark ? "#0FFFFFFF" : "#B3FFFFFF")
            .Replace("$STROKE$", dark ? "#18FFFFFF" : "#14000000")
            .Replace("$STROKE2$", dark ? "#8BFFFFFF" : "#72000000")
            .Replace("$ERR$", dark ? "#FF99A4" : "#C42B1C")
            .Replace("$ERRBG$", dark ? "#442726" : "#FDE7E9")
            .Replace("$ACCENT$", hex(accent))
            .Replace("$T_TITLE$", T("Liovera GTA VI Launcher Setup", "Liovera GTA VI Launcher Kurulumu"))
            .Replace("$T_GAMEDIR$", T("GTA VI game folder", "GTA VI oyun klasörü"))
            .Replace("$T_VODKA$", T("VODKA launcher", "VODKA başlatıcısı"))
            .Replace("$T_BROWSE$", T("Browse…", "Gözat…"))
            .Replace("$T_DESK$", T("Desktop shortcut", "Masaüstü kısayolu"))
            .Replace("$T_START$", T("Start menu shortcut", "Başlat menüsü kısayolu"))
            .Replace("$T_CANCEL$", T("Cancel", "İptal"))
            .Replace("$ONACCENT$", dark ? "#000000" : "#FFFFFF");  // Fluent: dark text on the lightened dark-mode accent
        var w = (Window)XamlReader.Parse(x);
        Func<string, object> el = n => w.FindName(n);
        var heading = (TextBlock)el("Heading"); var sub = (TextBlock)el("Sub");
        var installPage = (FrameworkElement)el("InstallPage"); var msgCard = (FrameworkElement)el("MsgCard");
        var msgIcon = (TextBlock)el("MsgIcon"); var msgText = (TextBlock)el("MsgText");
        var errCard = (FrameworkElement)el("ErrCard"); var errText = (TextBlock)el("ErrText");
        var primary = (Button)el("Primary"); var secondary = (Button)el("Secondary");
        secondary.Click += delegate { w.Close(); };  // IsCancel alone only closes windows opened with ShowDialog
        var vodkaText = (TextBlock)el("VodkaText");

        using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream("VI_logo.ico"))
        {
            var frames = new IconBitmapDecoder(s, BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames;
            ((Image)el("Logo")).Source = w.Icon = frames.OrderByDescending(f => f.PixelWidth).First();
        }

        // Mica backdrop (Windows 11 22H2+); keeps the solid background on older systems
        w.SourceInitialized += delegate
        {
            IntPtr h = new WindowInteropHelper(w).Handle;
            int on = dark ? 1 : 0; DwmSetWindowAttribute(h, 20, ref on, 4);  // dark title bar
            int mica = 2;
            if (DwmSetWindowAttribute(h, 38, ref mica, 4) == 0)
            {
                w.Background = Brushes.Transparent;
                HwndSource.FromHwnd(h).CompositionTarget.BackgroundColor = Colors.Transparent;
                var m = new Margins { L = -1, R = -1, T = -1, B = -1 };
                DwmExtendFrameIntoClientArea(h, ref m);
            }
        };

        Action<string, string> showMessage = (icon, text) =>
        {
            installPage.Visibility = Visibility.Collapsed; errCard.Visibility = Visibility.Collapsed;
            msgCard.Visibility = Visibility.Visible; msgIcon.Text = icon; msgText.Text = text;
        };
        Action<Exception> showError = e => { errText.Text = e.Message; errCard.Visibility = Visibility.Visible; };
        Action finish = () =>
        {
            primary.Content = T("Close", "Kapat"); secondary.Visibility = Visibility.Collapsed;
            primary.Click += delegate { w.Close(); };
        };

        if (uninstall)
        {
            heading.Text = T("Remove launcher", "Ba\u015Flat\u0131c\u0131y\u0131 kald\u0131r");
            sub.Text = ShortcutName;
            installPage.Visibility = Visibility.Collapsed;
            showMessage("\uE74D", T(
                "This removes PlayGTAVI.exe, discord_presence.ps1 and the title mod from the game folder and the " + ShortcutName + " shortcuts. VODKA and the game stay as they are.",
                "Bu i\u015Flem PlayGTAVI.exe, discord_presence.ps1 ve ba\u015Fl\u0131k modunu oyun klas\u00F6r\u00FCnden, " + ShortcutName + " k\u0131sayollar\u0131n\u0131 da kald\u0131r\u0131r. VODKA ve oyun oldu\u011Fu gibi kal\u0131r."));
            primary.Content = T("Remove", "Kald\u0131r");
            RoutedEventHandler remove = null;
            remove = delegate
            {
                try
                {
                    DoUninstall();
                    primary.Click -= remove;
                    heading.Text = T("Removed", "Kald\u0131r\u0131ld\u0131");
                    showMessage("\uE73E", T(Product + " has been removed.", Product + " kald\u0131r\u0131ld\u0131."));
                    finish();
                }
                catch (Exception e) { showError(e); }
            };
            primary.Click += remove;
            return w;
        }

        heading.Text = Product;
        sub.Text = T("Discord activity, the VI logo and a tidy tray for VODKA.", "VODKA için Discord etkinliği, VI logosu ve düzenli bir sistem tepsisi.");
        var dirText = (TextBlock)el("DirText");
        string gameDir = FindGameDir();
        string vodka = File.Exists(DefaultVodka) ? DefaultVodka : null;
        Action update = () =>
        {
            dirText.Text = gameDir ?? T("Not found. Choose " + GameExe, "Bulunamadı. " + GameExe + " dosyasını seçin");
            dirText.ToolTip = gameDir;
            vodkaText.Text = vodka ?? T("Not found. Choose vodka-launcher.exe", "Bulunamadı. vodka-launcher.exe dosyasını seçin");
            vodkaText.ToolTip = vodka;
            primary.IsEnabled = gameDir != null && vodka != null;
        };
        update();
        ((Button)el("BrowseGame")).Click += delegate
        {
            var dlg = new OpenFileDialog { Title = T("Find the GTA VI game (", "GTA VI oyununu bulun (") + GameExe + ")", Filter = T("GTA VI game", "GTA VI oyunu") + "|" + GameExe, FileName = GameExe };
            if (dlg.ShowDialog(w) == true) { gameDir = Path.GetDirectoryName(dlg.FileName); update(); }
        };
        ((Button)el("Browse")).Click += delegate
        {
            var dlg = new OpenFileDialog { Title = T("Find vodka-launcher.exe", "vodka-launcher.exe dosyasını bulun"), Filter = T("VODKA launcher", "VODKA başlatıcısı") + "|vodka-launcher.exe", FileName = "vodka-launcher.exe" };
            if (dlg.ShowDialog(w) == true) { vodka = dlg.FileName; update(); }
        };

        primary.Content = T("Install", "Yükle");
        RoutedEventHandler install = null;
        install = delegate
        {
            try
            {
                var links = new System.Collections.Generic.List<string>();
                if (((CheckBox)el("Desk")).IsChecked == true) links.Add(DesktopLnk);
                if (((CheckBox)el("Start")).IsChecked == true) links.Add(StartLnk);
                DoInstall(gameDir, vodka, links.ToArray(), true);
                primary.Click -= install;
                heading.Text = T("Ready to play", "Oynamaya haz\u0131r");
                sub.Text = T(Product + " is installed.", Product + " y\u00FCklendi.");
                string where = links.Count == 2 ? T("desktop or Start menu", "masa\u00FCst\u00FCnden veya Ba\u015Flat men\u00FCs\u00FCnden")
                             : links.Count == 1 && links[0] == DesktopLnk ? T("desktop", "masa\u00FCst\u00FCnden") : T("Start menu", "Ba\u015Flat men\u00FCs\u00FCnden");
                showMessage("\uE73E", links.Count > 0
                    ? T("Open " + ShortcutName + " from your " + where + ".", ShortcutName + " k\u0131sayolunu " + where + " a\u00E7\u0131n.")
                    : T("No shortcuts were made. Start PlayGTAVI.exe in the game folder to play.",
                        "K\u0131sayol olu\u015Fturulmad\u0131. Oynamak i\u00E7in oyun klas\u00F6r\u00FCndeki PlayGTAVI.exe dosyas\u0131n\u0131 \u00E7al\u0131\u015Ft\u0131r\u0131n."));
                finish();
            }
            catch (Exception e) { showError(e); }
        };
        primary.Click += install;
        return w;
    }

    static Color SystemAccent(bool dark)
    {
        object v = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\DWM", "AccentColor", null);
        Color c = v is int ? Color.FromRgb((byte)((int)v & 0xFF), (byte)(((int)v >> 8) & 0xFF), (byte)(((int)v >> 16) & 0xFF))
                           : Color.FromRgb(0x00, 0x67, 0xC0);  // Windows default blue
        if (!dark) return c;
        // Fluent uses a lighter accent shade on dark backgrounds
        Func<byte, byte> lift = b => (byte)(b + (255 - b) * 0.45);
        return Color.FromRgb(lift(c.R), lift(c.G), lift(c.B));
    }
}
