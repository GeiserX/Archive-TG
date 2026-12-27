#!/bin/bash
set -u

echo "=========================================="
echo "Telegram Backup - Authentication Setup"
echo "=========================================="
echo

if [ ! -f .env ]; then
    echo "[ERROR] .env file not found!"
    echo "Please copy .env.example to .env (and telegram.env.example to telegram.env for 10.0 Compose setups) and fill in your credentials."
    exit 1
fi

mkdir -p data/backups data/session

echo "Starting interactive authentication container..."
echo "You will be asked for your Telegram verification code."
echo

exit_code=0
docker compose run --rm telegram-backup auth || exit_code=$?

if [ "$exit_code" -eq 0 ]; then
    echo
    echo "[SUCCESS] Authentication completed!"
    echo "You can now run 'docker compose up -d' to start the backup service."
else
    echo
    echo "[ERROR] Authentication failed."
fi

exit "$exit_code"
