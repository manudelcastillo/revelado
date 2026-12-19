# Ejecutar después de cargo tauri build --bundles nsis en Windows.
param([string]$MakeNSIS = "$env:LOCALAPPDATA\tauri\NSIS-3.13\Bin\makensis.exe")
$ErrorActionPreference = 'Stop'
$id = [guid]::NewGuid().ToString()
$root = New-Item -ItemType Directory -Path "$env:TEMP\Revelado-$id"
$key = "Software\ReveladoTest-$id"
$reg = "HKCU:\$key"
$shell = New-Object -ComObject WScript.Shell
$nsis = Resolve-Path "$PSScriptRoot\..\src-tauri\target\release\nsis\x64"
try {
    # Aislar el registro, el perfil y las dos carpetas de accesos directos.
    $hook = Get-Content "$PSScriptRoot\..\src-tauri\windows\migrate.nsh" -Raw -Encoding UTF8
    $hook = $hook.Replace('$LOCALAPPDATA', '$EXEDIR').Replace('$SMPROGRAMS', '$EXEDIR\menu').Replace('$DESKTOP', '$EXEDIR\desktop')
    $hook = $hook.Replace('Software\Microsoft\Windows\CurrentVersion\Run', $key)
    if ($hook -match 'CurrentVersion\\Run|\$SMPROGRAMS|\$DESKTOP|\$LOCALAPPDATA') { throw 'Rutas sin aislar' }
    $hook | Set-Content "$root\hook.nsh" -Encoding UTF8
    @'
Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "check.exe"
!include LogicLib.nsh
!include Win\COM.nsh
!include Win\RestartManager.nsh
!include shell.nsh
!include process.nsh
!include hook.nsh
Section
  ${If} $EXEFILE == "revelado.exe"
    Sleep 15000
    Quit
  ${EndIf}
  StrCpy $INSTDIR "$EXEDIR\new"
  !insertmacro NSIS_HOOK_PREINSTALL
  !insertmacro NSIS_HOOK_POSTINSTALL
SectionEnd
'@ | Set-Content "$root\test.nsi" -Encoding UTF8
    Copy-Item "$nsis\shell.nsh","$nsis\process.nsh" $root
    & $MakeNSIS /V2 "/DUNINSTKEY=$key" "$root\test.nsi"
    if ($LASTEXITCODE) { throw 'Error de compilación NSIS' }
    foreach ($dir in 'menu','desktop','Revelado','new') { New-Item -ItemType Directory "$root\$dir" | Out-Null }
    $old = "$root\Revelado\revelado.exe"
    $new = "$root\new\revelado.exe"
    Copy-Item "$root\check.exe" $old
    Copy-Item "$root\check.exe" $new
    $menu = "$root\menu\Revelado.lnk"
    $desktop = "$root\desktop\Revelado.lnk"
    foreach ($file in $menu,$desktop) {
        $link = $shell.CreateShortcut($file)
        $link.TargetPath = $old
        $link.Save()
    }
    function Invoke-MigrationCheck {
        $p = Start-Process "$root\check.exe" -WindowStyle Hidden -Wait -PassThru
        if ($p.ExitCode) { throw "Error de migración $($p.ExitCode)" }
    }
    Invoke-MigrationCheck
    if (Test-Path $reg) { throw 'Se modificó una instalación limpia' }
    New-Item $reg | Out-Null
    Set-ItemProperty $reg DisplayVersion '0.1.0-beta'
    Set-ItemProperty $reg InstallLocation ('"' + $root + '\Revelado"')
    Set-ItemProperty $reg Revelado ('"' + $old + '"')
    $beta = Start-Process $old -WindowStyle Hidden -PassThru
    try {
        Start-Sleep -Milliseconds 400
        $blocked = Start-Process "$root\check.exe" -WindowStyle Hidden -Wait -PassThru
        if ($blocked.ExitCode -eq 0 -or $beta.HasExited -or (Get-ItemPropertyValue $reg Revelado) -ne ('"' + $old + '"')) {
            throw 'No se respetó la beta abierta'
        }
    } finally {
        if (!$beta.HasExited) { $beta.Kill(); $beta.WaitForExit() }
    }
    Invoke-MigrationCheck
    if ((Get-ItemPropertyValue $reg Revelado) -ne ('"' + $new + '"')) { throw 'Inicio incorrecto' }
    foreach ($file in $menu,$desktop) {
        if ($shell.CreateShortcut($file).TargetPath -ne $new) { throw "Destino incorrecto $file" }
    }
    Remove-ItemProperty $reg Revelado
    $link.TargetPath = "$root\check.exe"
    $link.Save()
    Invoke-MigrationCheck
    if ((Get-ItemProperty $reg).Revelado -or $shell.CreateShortcut($desktop).TargetPath -ne "$root\check.exe") {
        throw 'Se alteraron las preferencias del usuario'
    }
    'OK'
} finally {
    if (Test-Path $reg) { Remove-Item -LiteralPath $reg }
    if ($root.FullName -eq "$env:TEMP\Revelado-$id") { Remove-Item -LiteralPath $root.FullName -Recurse -Force }
}
