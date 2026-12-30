param([string]$ToolchainBin, [switch]$TestOnly, [string]$OutputDirectory = (Join-Path $PSScriptRoot "..\dist"))
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
if (-not $ToolchainBin) {
    $command = Get-Command cargo -ErrorAction SilentlyContinue
    if (-not $command) { throw 'Install Rust stable with the MSVC target, or provide -ToolchainBin.' }
    $ToolchainBin = Split-Path -Parent $command.Source
}
$previous = @{}
foreach ($name in @('PATH','RUSTC','CARGO_ENCODED_RUSTFLAGS')) { $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$consoleEncoding = [Console]::OutputEncoding
Push-Location $projectRoot
try {
    $env:PATH = $ToolchainBin + ';' + $env:PATH
    $env:RUSTC = Join-Path $ToolchainBin 'rustc.exe'
    $cargoCache = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $env:CARGO_ENCODED_RUSTFLAGS = @('-D','warnings','-C','target-feature=+crt-static',('--remap-path-prefix=' + $projectRoot + '=monitor-switcher'),('--remap-path-prefix=' + $cargoCache + '=registry'),('--remap-path-prefix=' + [IO.Path]::GetFullPath((Join-Path $ToolchainBin '..')) + '=toolchain')) -join [char]31
    & (Join-Path $ToolchainBin 'cargo.exe') fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { throw 'Formatting checks failed.' }
    & (Join-Path $ToolchainBin 'cargo.exe') test --locked
    if ($LASTEXITCODE -ne 0) { throw 'Regression tests failed.' }
    if (-not $TestOnly) {
        # Cargo resolves target directories (including CARGO_TARGET_DIR) and target triples.
        [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
        $artifacts = @(& (Join-Path $ToolchainBin 'cargo.exe') build --release --locked --bin DisVantage --message-format=json-render-diagnostics |
            ForEach-Object {
                $message = $_ | ConvertFrom-Json
                if ($message.reason -eq 'compiler-artifact' -and $message.target.name -eq 'DisVantage' -and
                    $message.target.kind -contains 'bin' -and $message.executable) {
                    $message.executable
                }
            })
        if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
        if ($artifacts.Count -ne 1) { throw 'Expected one DisVantage executable from Cargo.' }
        & (Join-Path $PSScriptRoot 'Write-BuildOutput.ps1') `
            -SourceExecutable $artifacts[0] `
            -OutputDirectory $OutputDirectory
    }
} finally {
    if (-not $TestOnly) { [Console]::OutputEncoding = $consoleEncoding }
    Pop-Location
    foreach ($name in $previous.Keys) {
        if ($null -eq $previous[$name]) {
            Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue
        } else {
            [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
        }
    }
}
