@echo off
chcp 65001 >nul
call "%KARAS_WINDOWS_VSDEVCMD%" -no_logo -arch=%KARAS_WINDOWS_NATIVE_ARCH% -host_arch=%KARAS_WINDOWS_NATIVE_ARCH%
if errorlevel 1 exit /b 1
echo KARAS_WINDOWS_NATIVE_ENVIRONMENT
set
