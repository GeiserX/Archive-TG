@echo off
echo ==========================================
echo Telegram Backup - Authentication Setup
echo ==========================================
echo.

if not exist .env (
    echo [ERROR] .env file not found!
    echo Please copy .env.example to .env (and telegram.env.example to telegram.env for 10.0 Compose setups) and fill in your credentials.
    pause
    exit /b 1
)

if not exist data\backups (
    mkdir data\backups
)
if not exist data\session (
    mkdir data\session
)

echo Starting interactive authentication container...
echo You will be asked for your Telegram verification code.
echo.

docker compose run --rm telegram-backup auth
set EXIT_CODE=%ERRORLEVEL%

echo.
if %EXIT_CODE% EQU 0 (
    echo [SUCCESS] Authentication completed!
    echo You can now run 'docker compose up -d' to start the backup service.
) else (
    echo [ERROR] Authentication failed.
)
pause
exit /b %EXIT_CODE%
