@echo off
if defined PADNORM_BUILD_HELPER (
    "%PADNORM_BUILD_HELPER%" --compile %*
) else (
    %*
)
exit /b %errorlevel%
