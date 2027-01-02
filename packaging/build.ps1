# Makes the package for the Microsoft Store in target\store. The Store signs it.
#
#   packaging\build.ps1         with the identity that Partner Center gave the app, from identity.json
#   packaging\build.ps1 -Test   with a made-up identity, to check the package before there is one
param([switch]$Test)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$output = Join-Path $root 'target\store'

function Invoke-Tool([string]$Tool, [string[]]$Arguments) {
    & $Tool @Arguments | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "$(Split-Path $Tool -Leaf) failed with exit code $LASTEXITCODE." }
}

function Get-SdkFolder {
    $bin = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $newest = Get-ChildItem $bin -Directory -Filter '10.*' -ErrorAction SilentlyContinue |
        Where-Object { Test-Path (Join-Path $_.FullName 'x64\makeappx.exe') } |
        Sort-Object { [version]$_.Name } | Select-Object -Last 1
    if (-not $newest) { throw 'The Windows SDK is missing. Install it with: winget install Microsoft.WindowsSDK.10.0.26100' }
    Join-Path $newest.FullName 'x64'
}

function Get-Identity {
    if ($Test) {
        return [pscustomobject]@{
            IdentityName = 'RusticPDF.Test'; Publisher = 'CN=Rustic PDF Test'; PublisherDisplayName = 'Rustic PDF Test'
        }
    }
    $path = Join-Path $PSScriptRoot 'identity.json'
    if (-not (Test-Path $path)) {
        throw 'packaging\identity.json is missing. Copy identity.example.json, and fill in what Partner Center shows under Product identity.'
    }
    $identity = Get-Content $path -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($key in 'IdentityName', 'Publisher', 'PublisherDisplayName') {
        if (-not $identity.$key) { throw "packaging\identity.json has no $key." }
    }
    $identity
}

# The Store wants four numbers. The first can't be 0, and the last has to be.
function Get-PackageVersion {
    $metadata = cargo metadata --no-deps --format-version 1 --manifest-path (Join-Path $root 'Cargo.toml') | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed.' }
    $version = $metadata.packages[0].version
    if ($version -notmatch '^[1-9]\d*\.\d+\.\d+$') { throw "The Store doesn't take version $version. It has to look like 1.2.3." }
    "$version.0"
}

# Many PCs don't have the Visual C++ runtime, and then the app would not start.
function Assert-RunsWithoutVisualC([string]$Program) {
    $text = [System.Text.Encoding]::GetEncoding(28591).GetString([System.IO.File]::ReadAllBytes($Program))
    if ($text.IndexOf('vcruntime140', [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
        throw "$Program needs vcruntime140.dll. Is RUSTFLAGS set? That overrides .cargo\config.toml."
    }
}

function New-Manifest($Identity, [string]$Version, [string]$Path) {
    $values = @{
        IdentityName = $Identity.IdentityName; Publisher = $Identity.Publisher
        PublisherDisplayName = $Identity.PublisherDisplayName; DisplayName = 'Rustic PDF'; Version = $Version
    }
    $text = Get-Content (Join-Path $PSScriptRoot 'AppxManifest.xml') -Raw -Encoding UTF8
    foreach ($key in $values.Keys) {
        $text = $text.Replace("{{$key}}", [System.Security.SecurityElement]::Escape($values[$key]))
    }
    [System.IO.File]::WriteAllText($Path, $text)
}

$sdk = Get-SdkFolder
$identity = Get-Identity
$version = Get-PackageVersion
$program = Join-Path $root 'target\release\toolkit.exe'
# Cargo only reads .cargo\config.toml from the folder it runs in.
Push-Location $root
try { Invoke-Tool 'cargo' @('build', '--release', '--locked', '--target-dir', (Join-Path $root 'target')) }
finally { Pop-Location }
Assert-RunsWithoutVisualC $program

$layout = Join-Path $output 'layout'
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $layout 'Assets') | Out-Null
Copy-Item $program $layout
Copy-Item (Join-Path $root 'assets\fonts\OFL.txt') (Join-Path $layout 'Google Sans license.txt')
Copy-Item (Join-Path $PSScriptRoot 'logos\*.png') (Join-Path $layout 'Assets')
New-Manifest $identity $version (Join-Path $layout 'AppxManifest.xml')

# Lists the sizes of each logo, so that Windows picks the sharpest.
$config = Join-Path $output 'priconfig.xml'
Invoke-Tool (Join-Path $sdk 'makepri.exe') @('createconfig', '/cf', $config, '/dq', 'en-US', '/o')
# Otherwise the sharper logos go in a file of their own, which is only read from a bundle of packages.
$settings = [xml](Get-Content $config -Raw)
$split = $settings.SelectSingleNode('/resources/packaging')
if ($split) { [void]$split.ParentNode.RemoveChild($split) }
$settings.Save($config)
Invoke-Tool (Join-Path $sdk 'makepri.exe') @('new', '/pr', $layout, '/cf', $config, '/of', (Join-Path $layout 'resources.pri'), '/o')

$suffix = if ($Test) { '_test' } else { '' }
$package = Join-Path $output "RusticPDF_${version}_x64$suffix.msix"
Invoke-Tool (Join-Path $sdk 'makeappx.exe') @('pack', '/d', $layout, '/p', $package, '/o')
Write-Host "Made $package"
