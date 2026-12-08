$ErrorActionPreference = 'Stop'
$PSModuleAutoLoadingPreference = 'None'

if ($sid -and [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value -ne $sid) {
    exit 2
}

$packageStream = $null
try {
    if ($sha256) {
        # Keep the verified file open without write or delete sharing through deployment.
        try {
            $packageStream = [IO.File]::Open($package, 'Open', 'Read', 'Read')
            $hasher = [Security.Cryptography.SHA256]::Create()
            try {
                $actual = [BitConverter]::ToString($hasher.ComputeHash($packageStream)).Replace('-', '')
                if ($actual -ne $sha256) { exit 3 }
            } finally {
                $hasher.Dispose()
            }
        } catch {
            exit 3
        }
    }

    # Load the system module explicitly before invoking the deployment cmdlet.
    Microsoft.PowerShell.Core\Import-Module "$PSHOME\Modules\Appx\Appx.psd1"
    try {
        Appx\Add-AppxPackage -Path $package -ErrorAction Stop
    } catch {
        # Return a bounded HRESULT from the deployment error. Raw stderr can include local paths.
        $match = [regex]::Match($_.Exception.Message, '(?i)\bHRESULT\s*:\s*0x(8007[0-9a-f]{4})\b')
        if ($match.Success) {
            $deploymentCode = [Convert]::ToUInt32($match.Groups[1].Value, 16)
            exit ([BitConverter]::ToInt32([BitConverter]::GetBytes($deploymentCode), 0))
        }

        $code = $_.Exception.HResult
        if (($code -band 0xffff0000) -eq 0x80070000) { exit $code }
        exit 1
    }
    exit 0
} catch {
    exit 1
} finally {
    if ($null -ne $packageStream) { $packageStream.Dispose() }
}
