# Discord Rich Presence for GTA VI. Talks to Discord's local IPC pipe directly: no dependencies.
# Shows the presence whenever VODKA runs the game.
#   -Launch : open the VODKA launcher, and quit once both it and the game are closed (used by Play GTA VI.bat).
#   -Test   : show the presence for 30 s without waiting for the game.
#   (no flag): watch forever, for a logon scheduled task.
param([switch]$Test, [switch]$Launch)

$ClientId = '1581096033423851522'
$GameProcess = 'game_scarlett_master'
$VodkaLauncher = 'C:\Program Files\vodka-win64\vodka-launcher.exe'  # same target as the desktop shortcut

function Send-Frame($pipe, [int]$op, $obj) {
    $body = [Text.Encoding]::UTF8.GetBytes(($obj | ConvertTo-Json -Depth 10 -Compress))
    $pipe.Write([BitConverter]::GetBytes($op), 0, 4)
    $pipe.Write([BitConverter]::GetBytes($body.Length), 0, 4)
    $pipe.Write($body, 0, $body.Length)
    $pipe.Flush()
}

function Read-Frame($pipe) {
    $hdr = New-Object byte[] 8
    $got = 0
    while ($got -lt 8) { $n = $pipe.Read($hdr, $got, 8 - $got); if ($n -le 0) { throw 'Discord closed the pipe' }; $got += $n }
    $len = [BitConverter]::ToInt32($hdr, 4)
    $buf = New-Object byte[] $len
    $got = 0
    while ($got -lt $len) { $n = $pipe.Read($buf, $got, $len - $got); if ($n -le 0) { throw 'Discord closed the pipe' }; $got += $n }
    [Text.Encoding]::UTF8.GetString($buf) | ConvertFrom-Json
}

function Connect-Discord {
    # Discord listens on the first free of discord-ipc-0..9
    foreach ($i in 0..9) {
        $p = New-Object IO.Pipes.NamedPipeClientStream('.', "discord-ipc-$i", [IO.Pipes.PipeDirection]::InOut)
        try { $p.Connect(300); return $p } catch { $p.Dispose() }
    }
    throw 'Discord is not running (no IPC pipe found).'
}

function Find-Game {
    # VODKA maps the game inside vodka.exe, so match vodka.exe launched with the game's exe
    Get-CimInstance Win32_Process -Filter "Name='vodka.exe'" |
        Where-Object CommandLine -like "*$GameProcess*" | Select-Object -First 1
}

Add-Type -Namespace W -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
'@
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$IconFile = Join-Path $PSScriptRoot 'VI_logo.ico'
$Tr = (Get-UICulture).TwoLetterISOLanguageName -eq 'tr'
function L($en, $tr) { if ($Tr) { $tr } else { $en } }

# ---------- Liovera launcher settings ----------
$SettingsFile = Join-Path $env:APPDATA 'Liovera GTA VI Launcher\settings.json'
function Get-Settings {
    $s = @{ discord = $true; trayLauncher = $true }
    try { (Get-Content $SettingsFile -Raw -ErrorAction Stop | ConvertFrom-Json).PSObject.Properties | ForEach-Object { $s[$_.Name] = [bool]$_.Value } } catch { }
    [pscustomobject]$s
}
$script:Settings = Get-Settings
$script:launcherHwnd = [IntPtr]::Zero  # set once the game runs

Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase
Add-Type -Namespace W -Name D -MemberDefinition @'
[DllImport("dwmapi.dll")] public static extern int DwmSetWindowAttribute(IntPtr h, int a, ref int v, int s);
[StructLayout(LayoutKind.Sequential)] public struct M { public int L, R, T, B; }
[DllImport("dwmapi.dll")] public static extern int DwmExtendFrameIntoClientArea(IntPtr h, ref M m);
'@

# Fluent flyout above the tray (like Mullvad's): toggles apply at once; it closes when it loses focus or on Esc
$FlyoutXaml = @'
<Window xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' xmlns:x='http://schemas.microsoft.com/winfx/2006/xaml'
        Title='Grand Theft Auto VI' Width='360' SizeToContent='Height' WindowStyle='None' ResizeMode='NoResize' ShowInTaskbar='False' Topmost='True'
        Background='$BG$' Foreground='$FG$' FontFamily='Segoe UI Variable Text, Segoe UI' FontSize='14' UseLayoutRounding='True'>
  <Window.Resources>
    <Style TargetType='CheckBox'>
      <Setter Property='Foreground' Value='$FG$'/><Setter Property='Cursor' Value='Hand'/>
      <Setter Property='Template'><Setter.Value><ControlTemplate TargetType='CheckBox'>
        <Grid Background='Transparent'>
          <Grid.ColumnDefinitions><ColumnDefinition/><ColumnDefinition Width='Auto'/></Grid.ColumnDefinitions>
          <ContentPresenter VerticalAlignment='Center' Margin='0,0,16,0'/>
          <Border x:Name='track' Grid.Column='1' Width='40' Height='20' CornerRadius='10' BorderThickness='1' BorderBrush='$STROKE2$' Background='Transparent'>
            <Ellipse x:Name='knob' Width='12' Height='12' Fill='$STROKE2$' HorizontalAlignment='Left' Margin='4,0'/></Border>
        </Grid>
        <ControlTemplate.Triggers>
          <Trigger Property='IsChecked' Value='True'>
            <Setter TargetName='track' Property='Background' Value='$ACCENT$'/><Setter TargetName='track' Property='BorderBrush' Value='$ACCENT$'/>
            <Setter TargetName='knob' Property='Fill' Value='$ONACCENT$'/><Setter TargetName='knob' Property='HorizontalAlignment' Value='Right'/></Trigger>
          <Trigger Property='IsMouseOver' Value='True'><Setter TargetName='track' Property='Opacity' Value='0.85'/></Trigger>
        </ControlTemplate.Triggers></ControlTemplate></Setter.Value></Setter>
    </Style>
    <Style x:Key='Card' TargetType='Border'>
      <Setter Property='Background' Value='$CARD$'/><Setter Property='BorderBrush' Value='$STROKE$'/><Setter Property='BorderThickness' Value='1'/>
      <Setter Property='CornerRadius' Value='6'/><Setter Property='Padding' Value='14,12'/><Setter Property='Margin' Value='0,0,0,4'/>
    </Style>
    <Style x:Key='Caption' TargetType='TextBlock'><Setter Property='FontSize' Value='12'/><Setter Property='Foreground' Value='$FG2$'/><Setter Property='TextWrapping' Value='Wrap'/></Style>
  </Window.Resources>
  <StackPanel Margin='16'>
    <StackPanel Orientation='Horizontal' Margin='0,0,0,16'>
      <Image x:Name='Logo' Width='40' Height='40' RenderOptions.BitmapScalingMode='HighQuality'/>
      <StackPanel Margin='12,0,0,0' VerticalAlignment='Center'>
        <TextBlock Text='Grand Theft Auto VI' FontFamily='Segoe UI Variable Display, Segoe UI' FontSize='18' FontWeight='SemiBold'/>
        <StackPanel Orientation='Horizontal' Margin='0,2,0,0'>
          <Ellipse x:Name='Dot' Width='8' Height='8' Margin='0,1,6,0'/>
          <TextBlock x:Name='Status' Style='{StaticResource Caption}'/>
        </StackPanel>
      </StackPanel>
    </StackPanel>
    <Border Style='{StaticResource Card}'>
      <CheckBox x:Name='Discord'><StackPanel><TextBlock Text='$T_DISCORD$'/><TextBlock Text='$T_DISCORD2$' Style='{StaticResource Caption}'/></StackPanel></CheckBox>
    </Border>
    <Border Style='{StaticResource Card}'>
      <CheckBox x:Name='Tray'><StackPanel><TextBlock Text='$T_TRAY$'/><TextBlock Text='$T_TRAY2$' Style='{StaticResource Caption}'/></StackPanel></CheckBox>
    </Border>
    <TextBlock Text='Liovera GTA VI Launcher $VER$' Style='{StaticResource Caption}' Margin='2,12,0,0'/>
  </StackPanel>
</Window>
'@

function Show-Settings {
    $dark = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -ErrorAction SilentlyContinue).AppsUseLightTheme -eq 0
    $abgr = [uint32](Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\DWM' -ErrorAction SilentlyContinue).AccentColor
    $accent = if ($abgr) { '#{0:X2}{1:X2}{2:X2}' -f ($abgr -band 0xFF), (($abgr -shr 8) -band 0xFF), (($abgr -shr 16) -band 0xFF) } else { '#0067C0' }
    if ($dark) { $accent = '#60CDFF' }  # Fluent's dark-mode accent stays light enough to read
    $ver = try { (Get-Item (Join-Path $PSScriptRoot 'PlayGTAVI.exe')).VersionInfo.ProductVersion } catch { '' }
    $x = $FlyoutXaml
    @{ BG = if ($dark) { '#2C2C2C' } else { '#F9F9F9' }; FG = if ($dark) { '#FFFFFF' } else { '#E4000000' }
       FG2 = if ($dark) { '#C5FFFFFF' } else { '#9E000000' }; CARD = if ($dark) { '#0DFFFFFF' } else { '#B3FFFFFF' }
       STROKE = if ($dark) { '#18FFFFFF' } else { '#14000000' }; STROKE2 = if ($dark) { '#8BFFFFFF' } else { '#72000000' }
       ACCENT = $accent; ONACCENT = if ($dark) { '#000000' } else { '#FFFFFF' }; VER = $ver
       T_DISCORD = L 'Discord activity' 'Discord etkinliği'
       T_DISCORD2 = L 'Show Grand Theft Auto VI on your Discord profile' 'Discord profilinde Grand Theft Auto VI''yı göster'
       T_TRAY = L 'Hide VODKA while playing' 'Oynarken VODKA''yı gizle'
       T_TRAY2 = L 'Keep the VODKA launcher in the tray until the game closes' 'Oyun kapanana kadar VODKA başlatıcısını tepside tut' }.GetEnumerator() |
        ForEach-Object { $x = $x.Replace("`$$($_.Key)`$", [Security.SecurityElement]::Escape($_.Value)) }
    $w = [Windows.Markup.XamlReader]::Parse($x)
    $w.Icon = $w.FindName('Logo').Source = [Windows.Media.Imaging.BitmapFrame]::Create([Uri]$IconFile)
    $running = $gameProc -and -not $gameProc.HasExited
    $w.FindName('Status').Text = if ($running) { L 'Running' 'Çalışıyor' } else { L 'Not running' 'Çalışmıyor' }
    $w.FindName('Dot').Fill = [Windows.Media.BrushConverter]::new().ConvertFromString($(if ($running) { '#6CCB5F' } else { '#8A8A8A' }))
    $discord = $w.FindName('Discord'); $tray = $w.FindName('Tray')
    $discord.IsChecked = $Settings.discord; $tray.IsChecked = $Settings.trayLauncher
    $save = {
        $script:Settings = [pscustomobject]@{ discord = [bool]$discord.IsChecked; trayLauncher = [bool]$tray.IsChecked }
        New-Item -ItemType Directory -Force (Split-Path $SettingsFile) | Out-Null
        [IO.File]::WriteAllText($SettingsFile, ($Settings | ConvertTo-Json))
        if (-not $Settings.trayLauncher -and $launcherHwnd -ne 0) { [void][W.U]::ShowWindow($launcherHwnd, 9) }
    }
    foreach ($c in $discord, $tray) { $c.add_Checked($save); $c.add_Unchecked($save) }

    $w.add_SourceInitialized({
        $h = [Windows.Interop.WindowInteropHelper]::new($w).Handle
        $v = [int]$dark; [void][W.D]::DwmSetWindowAttribute($h, 20, [ref]$v, 4)  # dark frame
        $v = 2; [void][W.D]::DwmSetWindowAttribute($h, 33, [ref]$v, 4)          # rounded corners
        $v = 3                                                                  # acrylic, like Windows flyouts (22H2+)
        if ([W.D]::DwmSetWindowAttribute($h, 38, [ref]$v, 4) -eq 0) {
            $w.Background = [Windows.Media.Brushes]::Transparent
            [Windows.Interop.HwndSource]::FromHwnd($h).CompositionTarget.BackgroundColor = [Windows.Media.Colors]::Transparent
            $m = New-Object W.D+M -Property @{ L = -1; R = -1; T = -1; B = -1 }; [void][W.D]::DwmExtendFrameIntoClientArea($h, [ref]$m)
        }
    })
    # Bottom right of the work area, above the tray
    $w.add_ContentRendered({ $a = [Windows.SystemParameters]::WorkArea; $w.Left = $a.Right - $w.ActualWidth - 12; $w.Top = $a.Bottom - $w.ActualHeight - 12; $w.Activate() })
    $w.Left = -10000  # off screen until measured
    $w.add_Deactivated({ $w.Close() })
    $w.add_KeyDown({ param($s, $e) if ($e.Key -eq 'Escape') { $w.Close() } })
    [void]$w.ShowDialog()
}

# Ask WM_CLOSE first so VODKA can shut down cleanly; force it only if it hangs
function Stop-Gracefully($procs) {
    foreach ($p in $procs) { [void]$p.CloseMainWindow() }
    foreach ($p in $procs) { if (-not $p.WaitForExit(8000)) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
}
function Confirm-Stop($text) {
    [Windows.Forms.MessageBox]::Show($text, 'Grand Theft Auto VI', 'YesNo', 'Warning', 'Button2') -eq 'Yes'
}

# The game window's title and icon are set from inside vodka.exe by the liovera_title.dll mod (no flicker).
# This handles the tray (VODKA launcher hidden while playing, right-click menu) and the Discord activity.
function Watch-GameWindow($gamePid) {
    $script:gameProc = Get-Process -Id $gamePid -ErrorAction SilentlyContinue
    if (-not $gameProc) { return }

    # Its MainWindowHandle is a Tao helper window, so find the real Tauri one
    $script:launcherHwnd = [W.U]::FindWindow('Tauri Window', 'VODKA')
    $script:launcherShown = $false
    $showLauncher = { $script:launcherShown = $true; if ($launcherHwnd -ne 0) { [void][W.U]::ShowWindow($launcherHwnd, 9); [void][W.U]::SetForegroundWindow($launcherHwnd) } }

    $menu = New-Object Windows.Forms.ContextMenuStrip
    $menu.Items.Add((L 'Show VODKA launcher' 'VODKA başlatıcısını göster'), $null, $showLauncher) | Out-Null
    $menu.Items.Add((L 'Stop game' 'Oyunu durdur'), $null, {
        if (Confirm-Stop (L "Stop Grand Theft Auto VI?`nUnsaved progress will be lost." "Grand Theft Auto VI durdurulsun mu?`nKaydedilmemiş ilerleme kaybolur.")) { Stop-Gracefully @($gameProc) }
    }) | Out-Null
    $menu.Items.Add((L 'Exit game and launcher' 'Oyundan ve başlatıcıdan çık'), $null, {
        if (Confirm-Stop (L "Close Grand Theft Auto VI and the VODKA launcher?`nUnsaved progress will be lost." "Grand Theft Auto VI ve VODKA başlatıcısı kapatılsın mı?`nKaydedilmemiş ilerleme kaybolur.")) {
            Stop-Gracefully @($gameProc)
            Stop-Gracefully @(Get-Process vodka-launcher -ErrorAction SilentlyContinue)
        }
    }) | Out-Null
    $menu.Items.Add((New-Object Windows.Forms.ToolStripSeparator)) | Out-Null
    $menu.Items.Add((L 'Liovera launcher settings…' 'Liovera başlatıcı ayarları…'), $null, { Show-Settings }) | Out-Null

    $tray = New-Object Windows.Forms.NotifyIcon
    $tray.Icon = New-Object Drawing.Icon $IconFile
    $tray.Text = 'Grand Theft Auto VI'
    $tray.ContextMenuStrip = $menu
    # Left click toggles the launcher; right click opens the menu
    $tray.add_MouseClick({ param($s, $e) if ($e.Button -eq 'Left') { if ($launcherShown) { $script:launcherShown = $false } else { & $showLauncher } } })
    $tray.Visible = $true

    $pipe = $null; $nextTry = Get-Date
    try {
    while (-not $gameProc.HasExited) {
        [Windows.Forms.Application]::DoEvents()  # lets the tray icon and its menu receive clicks
        # Keep re-hiding: VODKA's own auto-minimize would otherwise make it visible again
        if ($Settings.trayLauncher -and $launcherHwnd -ne 0 -and -not $launcherShown -and [W.U]::IsWindowVisible($launcherHwnd)) { [void][W.U]::ShowWindow($launcherHwnd, 0) }  # SW_HIDE
        # Discord activity follows the setting live; retry every 15 s while Discord is closed
        if ($Settings.discord -and -not $pipe -and (Get-Date) -ge $nextTry) {
            $pipe = try { Show-Presence $gamePid $gameProc.StartTime } catch { Write-Host $_ }
            if (-not $pipe) { $nextTry = (Get-Date).AddSeconds(15) }
        } elseif (-not $Settings.discord -and $pipe) { $pipe.Dispose(); $pipe = $null }
        Start-Sleep -Milliseconds 200
    }
    } finally {
        if ($pipe) { $pipe.Dispose() }
        $tray.Dispose(); $menu.Dispose()
        if ($launcherHwnd -ne 0 -and (Get-Process vodka-launcher -ErrorAction SilentlyContinue)) { [void][W.U]::ShowWindow($launcherHwnd, 9) }  # game closed: bring the launcher back
    }
}

function Show-Presence($gamePid, [datetime]$started) {
$pipe = Connect-Discord
Send-Frame $pipe 0 @{ v = 1; client_id = $ClientId }
$ready = Read-Frame $pipe
if ($ready.evt -ne 'READY') { throw "Handshake failed: $($ready | ConvertTo-Json -Compress)" }

Send-Frame $pipe 1 @{
    cmd   = 'SET_ACTIVITY'
    nonce = [guid]::NewGuid().ToString()
    args  = @{
        pid      = $gamePid
        activity = @{
            # No "on PC" header: Discord only sets that platform line for its own integrations (Xbox, PlayStation)
            timestamps = @{ start = ([DateTimeOffset]$started).ToUnixTimeSeconds() }  # game start, so the timer survives toggling
            assets     = @{ large_image = 'vi_logo'; large_text = 'Grand Theft Auto VI' }
        }
    }
}
$reply = Read-Frame $pipe
if ($reply.evt -eq 'ERROR') { throw "SET_ACTIVITY failed: $($reply.data.message)" }
Write-Host "Presence set as $($ready.data.user.username)."
$pipe  # presence lasts as long as this pipe is open; disposing it clears the activity
}

if ($Test) { $pipe = Show-Presence $PID (Get-Date); Start-Sleep 30; $pipe.Dispose(); return }

if ($Launch) {
    $mods = Join-Path $PSScriptRoot 'mods'
    $env:LARP_MODS_DIR = $mods  # VODKA before 0.7.0: inherited by the launcher and the vodka.exe it starts
    # VODKA 0.7.0+ starts the game with a clean environment, so the title mod goes into VODKA's documented mods folder
    # beside vodka.exe (also listed on its Mods page). Copied each launch so VODKA updates or moves can't lose it.
    $cfgPath = Join-Path $env:APPDATA 'app.skuza.vodka\launcher-config.json'
    try {
        $cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json
        $dest = Join-Path (Join-Path (Split-Path $cfg.paths.larpExe) 'mods') 'liovera_title.dll'
        $src = Join-Path $mods 'liovera_title.dll'
        # Disabled on VODKA's Mods page (renamed to .disabled): respect that
        if (-not (Test-Path "$dest.disabled") -and (-not (Test-Path $dest) -or (Get-FileHash $dest).Hash -ne (Get-FileHash $src).Hash)) {
            New-Item -ItemType Directory -Force (Split-Path $dest) | Out-Null
            Copy-Item $src $dest -Force
        }
        # Undo 1.0.2's "Mods folder" setting: the 0.7.0 launcher doesn't pass it to the game
        if ($cfg.paths.modsDir -eq $mods -and -not (Get-Process vodka-launcher -ErrorAction SilentlyContinue)) {
            $cfg.paths.modsDir = ''
            [IO.File]::WriteAllText($cfgPath, ($cfg | ConvertTo-Json -Depth 20))
        }
    } catch { Write-Host "Could not place the title mod: $_" }  # never block the launch over this
    $launcher = Start-Process $VodkaLauncher -WorkingDirectory (Split-Path $VodkaLauncher) -PassThru
}

# -Launch: stop once the launcher is closed and no game is running. Otherwise watch forever.
while (-not $Launch -or -not $launcher.HasExited -or (Find-Game)) {
    if ($game = Find-Game) {
        Watch-GameWindow $game.ProcessId
        Write-Host 'Game closed.'
    }
    Start-Sleep 5
}
