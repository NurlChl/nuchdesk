# Installs the newest Nuchdesk for the current user; run it again to update.
#
#   irm https://raw.githubusercontent.com/NurlChl/nuchdesk/main/install.ps1 | iex
#
# It downloads nuchdesk.exe from the GitHub release, stops if the file does not
# match the release's checksum, and runs "nuchdesk.exe --install". No
# administrator rights, and no security setting is changed.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'   # The progress bar makes Windows PowerShell download slowly.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $from = 'https://github.com/NurlChl/nuchdesk/releases/latest/download'
    $temp = Join-Path ([IO.Path]::GetTempPath()) ('nuchdesk-' + [guid]::NewGuid())
    $exe = Join-Path $temp 'nuchdesk.exe'
    $sums = Join-Path $temp 'SHA256SUMS.txt'
    New-Item -ItemType Directory $temp | Out-Null
    try {
        Write-Host 'Downloading Nuchdesk...'
        Invoke-WebRequest "$from/SHA256SUMS.txt" -OutFile $sums -UseBasicParsing
        Invoke-WebRequest "$from/nuchdesk.exe" -OutFile $exe -UseBasicParsing

        $line = Get-Content $sums | Where-Object { $_ -match '^[0-9a-f]{64}\s+\*?nuchdesk\.exe$' } | Select-Object -First 1
        if (-not $line) { throw 'The release has no checksum for nuchdesk.exe. Nothing was installed.' }
        if ((Get-FileHash $exe -Algorithm SHA256).Hash -ne $line.Substring(0, 64)) {
            throw 'The download does not match its checksum. Nothing was installed.'
        }

        # Where it is installed now, or the usual folder for a user's own programs.
        $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nuchdesk'
        $now = (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayIcon
        $folder = if ($now) { Split-Path $now } else { Join-Path $env:LOCALAPPDATA 'Programs\Nuchdesk' }

        $installed = Join-Path $folder 'nuchdesk.exe'
        # An open copy keeps running the old version until it is closed.
        $open = @(Get-Process nuchdesk -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installed })

        try {
            $run = Start-Process $exe -ArgumentList '--install', "`"$folder`"" -Wait -PassThru
        } catch {
            throw "Windows did not let Nuchdesk start: $($_.Exception.Message)"
        }
        if ($run.ExitCode -ne 0 -or (Get-FileHash $installed -ErrorAction SilentlyContinue).Hash -ne $line.Substring(0, 64)) { throw "Could not install into $folder." }
        if ($open) {
            Write-Host "Updated in $folder, but the old version is still open."
            Write-Host 'To finish: choose Quit on the Nuchdesk icon in the tray, open Nuchdesk again, and restart your AI apps.'
        } else {
            Write-Host "Installed in $folder. Opening Nuchdesk: press Connect next to your AI app."
            Start-Process $installed -ArgumentList '--app'
        }
    } finally {
        Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
    }
}
