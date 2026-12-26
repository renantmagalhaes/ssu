# Run in an interactive test account. The optional key test can start the
# system screenshot tool or replace the clipboard if the listener regresses.
param([switch]$TestPrintScreen)
$ErrorActionPreference='Stop'
$release = Join-Path $PSScriptRoot '..\target\release'
$root=Join-Path $env:LOCALAPPDATA 'Programs\SSU'
$appKey='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SSU.ScreenshotUtility'
$link=Join-Path ([Environment]::GetFolderPath('Startup')) 'SSU - Screenshot Utility.lnk'
$menu=Join-Path ([Environment]::GetFolderPath('Programs')) 'SSU'
$pref='HKCU:\Control Panel\Keyboard'
function Read-PrintScreenSetting {
    (Get-ItemProperty $pref -ErrorAction SilentlyContinue).PrintScreenKeyForSnippingEnabled
}
$before=Read-PrintScreenSetting
if ((Get-Process ssu -ErrorAction SilentlyContinue) -or (Test-Path $root) -or (Test-Path $appKey) -or (Test-Path $link) -or (Test-Path $menu)) { throw 'Existing SSU installation or process found. Skipping test.' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SsuCheck {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string className, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [StructLayout(LayoutKind.Sequential)]
    private struct CursorInfo {
        public int size, flags;
        public IntPtr cursor;
        public int x, y;
    }
    [DllImport("user32.dll")] private static extern bool GetCursorInfo(ref CursorInfo info);
    [DllImport("user32.dll")] private static extern IntPtr LoadCursorW(IntPtr instance, IntPtr id);
    public static bool ArrowVisible() {
        var info = new CursorInfo { size = Marshal.SizeOf(typeof(CursorInfo)) };
        return GetCursorInfo(ref info) && info.flags == 1 &&
            info.cursor == LoadCursorW(IntPtr.Zero, (IntPtr)32512); // IDC_ARROW
    }
    [DllImport("user32.dll")] private static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    public static IntPtr Picker() { return FindWindow("SSU.Region", null); }
    public static void PrintScreen() {
        keybd_event(0x2c, 0x37, 1, UIntPtr.Zero);
        keybd_event(0x2c, 0x37, 3, UIntPtr.Zero);
    }
}
'@
function Test-SsuListener { [SsuCheck]::FindWindow('SSU.PrintScreen.Listener','SSU') -ne [IntPtr]::Zero }
if (Test-SsuListener) {throw 'SSU listener already running'}
try {
    $install=Start-Process -FilePath "$release\SSU-Setup-x64.exe" -ArgumentList '/S' -WindowStyle Hidden -PassThru
    if (!$install.WaitForExit(30000) -or $install.ExitCode -ne 0) {throw 'Setup failed'}
    for($i=0;$i -lt 50 -and !(Test-SsuListener);$i++){ Start-Sleep -Milliseconds 100 }
    if (!(Test-SsuListener)) {throw 'No listener window'}
    if (!(Test-Path $link) -or !(Test-Path $menu) -or !(Test-Path $appKey)) {throw 'Missing Windows registration'}
    $shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut($link)
    if ($shortcut.Arguments -ne '--listen' -or $shortcut.TargetPath -ne "$root\ssu.exe") {throw 'Wrong startup target'}
    if ((Get-FileHash "$root\ssu.exe").Hash -ne (Get-FileHash "$release\ssu.exe").Hash) {throw 'Different binary installed'}
    if ($before -ne (Read-PrintScreenSetting)) {throw 'Keyboard preference changed'}
    Write-Output 'Listener, startup shortcut, installed binary, application registration and keyboard preference OK'
    $second=Start-Process -FilePath "$root\ssu.exe" -ArgumentList '--listen' -WindowStyle Hidden -PassThru
    if (!$second.WaitForExit(5000) -or $second.ExitCode -ne 0 -or !(Test-SsuListener)) { throw 'Single instance check failed' }
    Write-Output 'Single instance OK'
    if ($TestPrintScreen) {
        foreach ($modifier in 0x10,0x11,0x12,0x5b,0x5c) {
            if ([SsuCheck]::GetAsyncKeyState($modifier) -lt 0) {throw 'Modifier held during test'}
        }
        $sequence = [SsuCheck]::GetClipboardSequenceNumber()
        [SsuCheck]::PrintScreen()
        for ($i=0; $i -lt 100 -and [SsuCheck]::Picker() -eq [IntPtr]::Zero; $i++) {
            Start-Sleep -Milliseconds 50
        }
        $picker = [SsuCheck]::Picker()
        if ($picker -eq [IntPtr]::Zero) {throw 'Print Screen did not open the selector'}
        Start-Sleep -Milliseconds 150
        $arrow = [SsuCheck]::ArrowVisible()
        if (![SsuCheck]::PostMessage($picker, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)) {throw 'Cannot cancel selector'}
        for ($i=0; $i -lt 50 -and [SsuCheck]::Picker() -ne [IntPtr]::Zero; $i++) {
            Start-Sleep -Milliseconds 100
        }
        if ([SsuCheck]::Picker() -ne [IntPtr]::Zero) {throw 'Selector stayed open'}
        if (!$arrow) {throw 'Expected the standard arrow cursor in the region selector'}
        if ($sequence -ne [SsuCheck]::GetClipboardSequenceNumber()) {throw 'Clipboard changed'}
        Write-Output 'Print Screen opened the selector and cancellation left the clipboard unchanged.'
    }
} finally {
    if (Test-Path "$root\Uninstall.exe") {
        $uninstall=Start-Process -FilePath "$root\Uninstall.exe" -ArgumentList '/S' -WindowStyle Hidden -PassThru
        if (!$uninstall.WaitForExit(15000)) {throw 'Uninstall timeout'}
        for($i=0;$i -lt 120 -and (Test-Path $root);$i++){ Start-Sleep -Milliseconds 100 }
        if ((Test-Path $link) -or (Test-Path $root) -or (Test-Path $menu) -or (Test-Path $appKey) -or (Test-SsuListener) -or ($before -ne (Read-PrintScreenSetting))) {throw 'Uninstall cleanup incomplete'}
        Write-Output 'Uninstalled. SSU process, install directory, shortcuts and registration removed. Keyboard preference unchanged.'
    }
}
