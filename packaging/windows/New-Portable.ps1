# Create a portable ZIP from an official Windows release without installing it.
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position = 0)]
    [string] $Installer
)

$ErrorActionPreference = 'Stop'
$msi = Get-Item -LiteralPath $Installer
if ($msi.Name -notmatch '^OpenCADStudio-.+-windows-(x86_64|arm64)-installer\.msi$') {
    throw 'Select an OpenCADStudio Windows release MSI with its original filename.'
}
$zip = Join-Path $msi.DirectoryName ($msi.Name -replace '-installer\.msi$', '-portable-lisp.zip')
if (Test-Path -LiteralPath $zip) {
    throw "Output already exists: $zip"
}
if ((Get-AuthenticodeSignature -LiteralPath $msi.FullName).Status -ne 'Valid') {
    throw 'The Windows signature on the installer could not be verified.'
}

# /a creates an administrative image. Keep the application and its sibling
# plugins together, without including the administrative MSI in the archive.
$stage = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$null = New-Item -ItemType Directory -Path $stage
try {
    $argsMsi = '/a "{0}" TARGETDIR="{1}" /qn /norestart' -f $msi.FullName, $stage
    $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $argsMsi -Wait -PassThru -WindowStyle Hidden
    if ($process.ExitCode -ne 0) {
        throw "Windows Installer extraction failed with exit code $($process.ExitCode)."
    }

    $app = Join-Path $stage 'Open CAD Studio'
    $plugin = Join-Path $app 'plugins\opencad.lisp_and_ide'
    $exe = Join-Path $app 'OpenCADStudio.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw 'The application executable is missing from the MSI.'
    }
    foreach ($file in 'plugin.toml', 'opencad.lisp_and_ide.dll', 'opencad_lisp_ide.exe', 'tutorials\index.html') {
        if (-not (Test-Path -LiteralPath (Join-Path $plugin $file) -PathType Leaf)) {
            throw "Incomplete OpenCAD LISP bundle. Missing $file."
        }
    }

    $archive = Join-Path $stage 'portable.zip'
    Compress-Archive -LiteralPath $exe, (Join-Path $app 'plugins') -DestinationPath $archive
    [IO.File]::Move($archive, $zip)
    Write-Output $zip
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
