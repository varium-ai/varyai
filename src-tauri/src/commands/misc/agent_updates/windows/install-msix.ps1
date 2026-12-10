# Elevated MSIX verifier and installer.
# Variables $p (package path), $h (expected SHA-256 hex), and $s (invoking user SID)
# are prepended by deployment.rs. Keep this file free of double quotes so it can be
# passed directly inside PowerShell -Command "..." without exceeding ShellExecuteExW limits.
$ErrorActionPreference = 'Stop'

if ($s -and [Security.Principal.WindowsIdentity]::GetCurrent().User.Value -ne $s) {
    exit 2
}

$f = $null
try {
    # Keep the verified file open without write or delete sharing through deployment.
    try {
        $f = [IO.File]::Open($p, 'Open', 'Read', 'Read')
        $x = [Security.Cryptography.SHA256]::Create()
        try {
            if ([BitConverter]::ToString($x.ComputeHash($f)).Replace('-', '') -ne $h) { exit 3 }
        } finally {
            $x.Dispose()
        }
    } catch {
        exit 3
    }

    # A clean session may need to auto-load dependencies while processing the Appx manifest.
    # Limit discovery in this process to the trusted Windows PowerShell module directory.
    try {
        $env:PSModulePath = $PSHOME + '\Modules'
        $PSModuleAutoLoadingPreference = 'All'
        Microsoft.PowerShell.Core\Import-Module ($PSHOME + '\Modules\Appx\Appx.psd1')
    } catch {
        exit 4
    }

    try {
        Appx\Add-AppxPackage -Path $p -ErrorAction Stop
    } catch {
        # Return a bounded HRESULT from the deployment error. Raw stderr can include local paths.
        $t = ''
        if ($_.ErrorDetails -and $_.ErrorDetails.Message) { $t = $_.ErrorDetails.Message }
        $hr = 0
        $fb = 0
        $e = $_.Exception
        while ($null -ne $e) {
            if ($e.Message) { $t += ' ' + $e.Message }
            $c = $e.HResult
            if ($c -lt 0) {
                if (($c -band 0xffff0000) -ne 0x80130000) {
                    if ($hr -eq 0) { $hr = $c }
                } elseif ($fb -eq 0) {
                    $fb = $c
                }
            }
            $e = $e.InnerException
        }
        $m = [regex]::Match($t, '(?i)HRESULT\s*[:\uFF1A]\s*0x(8[0-9a-f]{7})(?![0-9a-f])')
        if (-not $m.Success) { $m = [regex]::Match($t, '(?i)(?<![0-9a-f])0x(8[0-9a-f]{7})(?![0-9a-f])') }
        if ($m.Success) { exit ([Convert]::ToInt32($m.Groups[1].Value, 16)) }
        if ($hr -ne 0) { exit $hr }
        if ($fb -ne 0) { exit $fb }
        exit 5
    }
    exit 0
} catch {
    exit 6
} finally {
    if ($null -ne $f) { $f.Dispose() }
}
