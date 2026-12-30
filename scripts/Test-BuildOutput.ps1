# Language: en-GB
# Synthetic files only; no Rust build, installation or user data is used.
$ErrorActionPreference = 'Stop'
$fixture = Join-Path ([IO.Path]::GetTempPath()) ('dv-output-' + [guid]::NewGuid().ToString('N'))
$output = Join-Path $fixture 'output with spaces'
$source = Join-Path $fixture 'synthetic.exe'
$writer = Join-Path $PSScriptRoot 'Write-BuildOutput.ps1'
$executable = Join-Path $output 'DisVantage.exe'
$checksum = Join-Path $output 'SHA256SUMS.txt'
$encoding = [Text.UTF8Encoding]::new($false)

function Assert-Output([string]$ExpectedHash) {
    if ((Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash -ne $ExpectedHash) {
        throw 'The packaged executable does not match the synthetic input.'
    }
    $contents = [IO.File]::ReadAllText($checksum)
    if ($contents -cne "# Language: en-GB`n$ExpectedHash  DisVantage.exe`n") {
        throw 'The generated checksum or language metadata does not match the executable.'
    }
}

New-Item -ItemType Directory -Path $fixture | Out-Null
try {
    New-Item -ItemType Directory -Path $output | Out-Null
    [IO.File]::WriteAllBytes($source, [byte[]](1, 2, 3, 4))
    [IO.File]::WriteAllBytes($executable, [byte[]](9, 9))
    [IO.File]::WriteAllText($checksum, 'stale checksum', $encoding)
    $firstHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    & $writer -SourceExecutable $source -OutputDirectory $output | Out-Null
    Assert-Output $firstHash

    [IO.File]::WriteAllBytes($source, [byte[]](5, 6, 7, 8))
    $secondHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    if ($secondHash -eq $firstHash) { throw 'Synthetic inputs unexpectedly have equal hashes.' }
    $lockPath = Join-Path $output '.disvantage-build.lock'
    $guard = [IO.File]::Open($lockPath, 'CreateNew', 'Write', 'None')
    $rejected = $false
    try { & $writer -SourceExecutable $source -OutputDirectory $output | Out-Null }
    catch { $rejected = $true }
    finally { $guard.Dispose(); [IO.File]::Delete($lockPath) }
    if (-not $rejected) { throw 'Concurrent writer was accepted.' }
    Assert-Output $firstHash

    # A locked manifest must leave the previous release intact.
    $lock = [IO.File]::Open($checksum, 'Open', 'Read', 'None')
    $rejected = $false
    try { & $writer -SourceExecutable $source -OutputDirectory $output | Out-Null }
    catch { $rejected = $true }
    finally { $lock.Dispose() }
    if (-not $rejected) { throw 'Locked checksum was ignored.' }
    Assert-Output $firstHash
    if (@(Get-ChildItem -LiteralPath $output -Force).Count -ne 2) { throw 'Unexpected staging files after rollback.' }

    & $writer -SourceExecutable $source -OutputDirectory $output | Out-Null
    Assert-Output $secondHash

    $checksumBytes = [IO.File]::ReadAllBytes($checksum)
    if ($checksumBytes.Length -ge 3 -and $checksumBytes[0] -eq 0xEF -and $checksumBytes[1] -eq 0xBB -and $checksumBytes[2] -eq 0xBF) {
        throw 'Checksum output unexpectedly contains a UTF-8 byte-order mark.'
    }
    $before = [IO.File]::ReadAllText($checksum)
    $rejected = $false
    try { & $writer -SourceExecutable (Join-Path $fixture 'missing.exe') -OutputDirectory $output | Out-Null }
    catch { $rejected = $true }
    if (-not $rejected) { throw 'Missing executable was accepted.' }
    if ([IO.File]::ReadAllText($checksum) -cne $before) { throw 'Missing input changed the checksum.' }
    Assert-Output $secondHash
    [pscustomobject]@{ BuildOutputRegressionChecks = 8; Result = 'PASS'; UsesSyntheticFixtures = $true }
} finally {
    if ([IO.File]::GetAttributes($fixture) -band [IO.FileAttributes]::ReparsePoint) { throw "Unexpected link at $fixture" }
    Remove-Item -LiteralPath $fixture -Recurse -Force
}
