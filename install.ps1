# Installs Pepo on Windows, or updates it if it is already installed.
#
#   irm https://raw.githubusercontent.com/hdbz1/Pepo/main/install.ps1 | iex
#
# Run the same command again later to update. To choose the folder or a specific release,
# set these before running:
#   $env:PEPO_INSTALL_DIR = "D:\Pepo"     (default: %LOCALAPPDATA%\Pepo)
#   $env:PEPO_VERSION     = "v0.2.3"      (default: the newest release)
#
# Only pepo.exe and a small version file next to it are written.
# Your worlds and settings are never touched.

function Install-Pepo {
    # Set inside the function so the caller's own PowerShell session is left as it was.
    $ErrorActionPreference = "Stop"
    $ProgressPreference = "SilentlyContinue"
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $repo = "hdbz1/Pepo"
    $asset = "pepo-windows-x86_64"

    if ($env:PROCESSOR_ARCHITECTURE -ne "AMD64" -and $env:PROCESSOR_ARCHITEW6432 -ne "AMD64") {
        throw "There is no build for this processor ($env:PROCESSOR_ARCHITECTURE). Build from source instead (see the README)."
    }

    $dir = $env:PEPO_INSTALL_DIR
    if (-not $dir) { $dir = Join-Path $env:LOCALAPPDATA "Pepo" }

    $tag = $env:PEPO_VERSION
    if (-not $tag) {
        # The newest release tag, read from where GitHub's "latest" page redirects to.
        $response = Invoke-WebRequest -Uri "https://github.com/$repo/releases/latest" -Method Head -UseBasicParsing
        $final = if ($response.BaseResponse.ResponseUri) { $response.BaseResponse.ResponseUri.AbsoluteUri }
                 else { $response.BaseResponse.RequestMessage.RequestUri.AbsoluteUri }
        if ($final -notmatch "/releases/tag/([^/]+)$") {
            throw "Could not find the newest release. Check your connection, or set `$env:PEPO_VERSION."
        }
        $tag = $Matches[1]
    }
    if (-not $tag.StartsWith("v")) { $tag = "v$tag" }

    $exe = Join-Path $dir "pepo.exe"
    $marker = Join-Path $dir ".pepo-version"
    $installed = ""
    if ((Test-Path $marker) -and (Test-Path $exe)) { $installed = (Get-Content $marker -Raw).Trim() }
    if ($installed -eq $tag) {
        Write-Host "Pepo $tag is already installed in $dir. Nothing to do."
        return
    }

    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $tmp = Join-Path $dir (".pepo-install-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        $base = "https://github.com/$repo/releases/download/$tag"
        $zip = Join-Path $tmp "$asset.zip"
        Write-Host "Downloading Pepo $tag ($asset)..."
        Invoke-WebRequest -Uri "$base/$asset.zip" -OutFile $zip -UseBasicParsing

        $sums = Join-Path $tmp "SHA256SUMS"
        $haveSums = $true
        try { Invoke-WebRequest -Uri "$base/SHA256SUMS" -OutFile $sums -UseBasicParsing } catch { $haveSums = $false }
        if ($haveSums) {
            $want = ""
            foreach ($line in Get-Content $sums) {
                $parts = $line -split "\s+", 2
                if ($parts.Count -eq 2 -and $parts[1].TrimStart("*") -eq "$asset.zip") { $want = $parts[0] }
            }
            if (-not $want) { throw "The release's checksum list has no entry for $asset.zip." }
            $got = (Get-FileHash -Algorithm SHA256 $zip).Hash
            if ($got -ne $want) { throw "The download does not match its checksum. Try again." }
        } else {
            throw "Could not get this release's checksum list, so the download cannot be checked. Try again."
        }

        Expand-Archive -Path $zip -DestinationPath $tmp -Force
        $new = Join-Path (Join-Path $tmp $asset) "pepo.exe"
        if (-not (Test-Path $new)) { throw "The download did not contain pepo.exe." }

        # A running pepo.exe cannot be overwritten, but it can be renamed out of the way.
        $old = "$exe.old"
        if (Test-Path $old) { Remove-Item $old -Force -ErrorAction SilentlyContinue }
        if (Test-Path $exe) { Move-Item $exe $old -Force }
        Move-Item $new $exe -Force
        Remove-Item $old -Force -ErrorAction SilentlyContinue
        Set-Content -Path $marker -Value $tag -Encoding ascii
    } finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }

    if ($installed) {
        Write-Host "Updated Pepo from $installed to $tag in $dir."
        Write-Host "Restart any running server to use the new version."
    } else {
        Write-Host "Installed Pepo $tag to $exe."
        Write-Host ""
        Write-Host "To start a server, make a folder for it and run pepo.exe there:"
        Write-Host "    mkdir `$HOME\my-server; cd `$HOME\my-server; & `"$exe`""
        Write-Host "Run this installer again at any time to update."
    }
}

Install-Pepo
