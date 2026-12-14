# Run in a child scope when the script is piped to Invoke-Expression.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    if ($env:OS -ne 'Windows_NT') { throw 'Use install.sh on macOS and Linux.' }
    $release = '0.1.0-rc.1'
    $version = if ($env:TONKA_VERSION) { $env:TONKA_VERSION } else { $release }
    if ($version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?\z') {
        throw "Expected a version like $release"
    }
    $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    switch ($arch) {
        'AMD64' {
            $cpu = 'x86_64'
            $expected = 'be083b3d352f705e4bd1db1587b7173e9692929863e23bba130cc26e07fe67ab'
        }
        'ARM64' {
            $cpu = 'aarch64'
            $expected = 'f4ee4644f6653664218855d5337a462a4f1e08e6075473d91a4989a6cddde2a8'
        }
        default { throw "Unsupported architecture: $arch. Use Windows x64 or ARM64." }
    }
    $dir = if ($env:TONKA_INSTALL_DIR) { $env:TONKA_INSTALL_DIR } else { "$HOME\.local\bin" }
    if ($dir -notmatch '^[a-zA-Z]:[\\/]') { throw 'TONKA_INSTALL_DIR must be an absolute path on a local drive.' }
    $bin = Join-Path $dir 'tonka.exe'
    $existing = Get-Item -LiteralPath $bin -Force -ErrorAction SilentlyContinue
    if ($existing -and ($existing.PSIsContainer -or ($existing.Attributes -band [IO.FileAttributes]::ReparsePoint))) {
        throw "Refusing to replace a directory or link: $bin"
    }
    $tmp = Join-Path $dir ('.tonka.' + [guid]::NewGuid().ToString('N'))
    $url = "https://github.com/nilparra-dev/tonka/releases/download/v$version/tonka-$version-$cpu-pc-windows-msvc.zip"
    [void][IO.Directory]::CreateDirectory($tmp)
    try {
        if ($version -ne $release) {
            Invoke-WebRequest -UseBasicParsing -Uri "$url.sha256" -OutFile "$tmp\checksum"
            $expected = ((Get-Content -LiteralPath "$tmp\checksum" -Raw) -split '\s+')[0]
        }
        $zip = Join-Path $tmp 'tonka.zip'
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $zip
        if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) {
            throw "SHA-256 mismatch for $cpu"
        }
        Expand-Archive -LiteralPath $zip -DestinationPath $tmp
        $exe = Join-Path $tmp 'tonka.exe'
        if ((& $exe -V) -ne "tonka $version" -or $LASTEXITCODE) { throw 'Unexpected binary version' }
        if ([IO.File]::Exists($bin)) {
            [IO.File]::Replace($exe, $bin, "$tmp\previous.exe")
        } else {
            [IO.File]::Move($exe, $bin)
        }
    } finally {
        Remove-Item -LiteralPath $tmp -Force -Recurse
    }
    Write-Output "Installed tonka $version at $bin"
    if (!$env:TONKA_INSTALL_DIR) {
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (($userPath -split ';') -notcontains $dir) {
            [Environment]::SetEnvironmentVariable('Path', "$dir;$userPath", 'User')
        }
        if (($env:Path -split ';')[0] -ne $dir) { $env:Path = "$dir;$env:Path" }
    }
}
