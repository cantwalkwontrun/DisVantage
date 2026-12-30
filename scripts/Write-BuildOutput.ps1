# Language: en-GB
param(
    [Parameter(Mandatory)][string]$SourceExecutable,
    [Parameter(Mandatory)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $SourceExecutable -PathType Leaf)) {
    throw 'The built executable is missing; output files were not changed.'
}
$OutputDirectory = (New-Item -ItemType Directory -Path $OutputDirectory -Force).FullName
$executable = Join-Path $OutputDirectory 'DisVantage.exe'
$checksum = Join-Path $OutputDirectory 'SHA256SUMS.txt'
# Keep replacements on the destination volume so a failed copy cannot truncate a release.
$prefix = Join-Path $OutputDirectory ([guid]::NewGuid().ToString('N'))
$binary = "$prefix.exe.tmp"
$manifest = "$prefix.txt.tmp"
$backup = "$prefix.bak"
$oldManifest = "$prefix.txt.bak"
# A second writer must not replace either file while this pair is being committed.
$lockPath = Join-Path $OutputDirectory '.disvantage-build.lock'
$guard = [IO.FileStream]::new($lockPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write,
    [IO.FileShare]::None, 1, [IO.FileOptions]::DeleteOnClose)
try {
    Copy-Item -LiteralPath $SourceExecutable -Destination $binary
    $hash = Get-FileHash -LiteralPath $binary -Algorithm SHA256
    [IO.File]::WriteAllText($manifest, "# Language: en-GB`n$($hash.Hash)  DisVantage.exe`n", [Text.UTF8Encoding]::new($false))
    $existing = [IO.File]::Exists($executable)
    if ($existing) { [IO.File]::Replace($binary, $executable, $backup) }
    else { [IO.File]::Move($binary, $executable) }
    try {
        if ([IO.File]::Exists($checksum)) { [IO.File]::Replace($manifest, $checksum, $oldManifest) }
        else { [IO.File]::Move($manifest, $checksum) }
    } catch {
        if ($existing) { [IO.File]::Replace($backup, $executable, $binary) }
        else { [IO.File]::Delete($executable) }
        throw
    }
    if ($existing) { [IO.File]::Delete($backup) }
    [IO.File]::Delete($oldManifest)
    $hash.Path = $executable
    $hash
} finally {
    try {
        [IO.File]::Delete($binary)
        [IO.File]::Delete($manifest)
    } finally {
        $guard.Dispose()
    }
}
