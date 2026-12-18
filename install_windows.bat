
@echo off
setlocal EnableExtensions
title The Last Signal - Installation
cd /d "%~dp0"

echo.
echo ============================================
echo       THE LAST SIGNAL - INSTALLATEUR
echo ============================================
echo.
echo Cet installateur va preparer votre PC.
echo Une connexion Internet est necessaire.
echo L'installation peut prendre plusieurs minutes.
echo.

REM ============================================
REM 0 - VERIFICATIONS GENERALES
REM ============================================

echo [0/8] Verification des droits administrateur...

net session >nul 2>&1
if errorlevel 1 (
    echo ERREUR : lancez ce fichier en administrateur.
    pause
    exit /b 1
)

where winget >nul 2>&1
if errorlevel 1 (
    echo ERREUR : Winget est introuvable.
    pause
    exit /b 1
)

if not exist "requirements.txt" (
    echo ERREUR : requirements.txt introuvable.
    pause
    exit /b 1
)

REM ============================================
REM 1 - PYTHON
REM ============================================

echo.
echo [1/8] Verification de Python 3.14...

py -3.14 --version >nul 2>&1

if errorlevel 1 (
    echo Installation de Python...

    winget install --id Python.Python.3.14 --exact --silent --accept-package-agreements --accept-source-agreements
    if errorlevel 1 goto error_python
)

set "PATH=%LocalAppData%\Programs\Python\Python314;%LocalAppData%\Programs\Python\Python314\Scripts;%PATH%"

py -3.14 --version
if errorlevel 1 goto error_python

REM ============================================
REM 2 - GIT
REM ============================================

echo.
echo [2/8] Verification de Git...

where git >nul 2>&1

if errorlevel 1 (
    echo Installation de Git...

    winget install --id Git.Git --exact --silent --accept-package-agreements --accept-source-agreements
    if errorlevel 1 goto error_git
)

where git >nul 2>&1
if errorlevel 1 goto error_git

git --version

REM ============================================
REM 3 - REPARATION ET INSTALLATION DE RUST
REM ============================================

echo.
echo [3/8] Installation et verification de Rust...

set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

where rustup >nul 2>&1

if errorlevel 1 (
    echo Rustup introuvable. Installation...

    winget install --id Rustlang.Rustup --exact --silent --accept-package-agreements --accept-source-agreements
    if errorlevel 1 goto error_rust
)

REM Actualiser le PATH
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

where rustup >nul 2>&1
if errorlevel 1 goto error_rust

echo.
echo Reinstallation forcee de Rust Stable...

rustup toolchain install stable --profile minimal --force
if errorlevel 1 goto error_rust

echo.
echo Configuration de Rust Stable...

rustup default stable
if errorlevel 1 goto error_rust

echo.
echo Verification de rustc...

rustc --version
if errorlevel 1 goto error_rust

echo.
echo Verification de Cargo...

cargo --version
if errorlevel 1 goto error_rust

echo.
echo Rust et Cargo : OK

REM ============================================
REM 4 - VISUAL STUDIO BUILD TOOLS
REM ============================================

echo.
echo [4/8] Verification des outils C++...

set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"

set "VS_PATH="

if exist "%VSWHERE%" (
    for /f "usebackq delims=" %%A in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VS_PATH=%%A"
)

if defined VS_PATH goto vs_ready

echo Verification de l'espace disque...

for /f %%A in ('powershell -NoProfile -Command "[math]::Floor((Get-PSDrive -Name $env:SystemDrive.TrimEnd(':')).Free / 1GB)"') do set "FREE_GB=%%A"

echo Espace libre : %FREE_GB% Go

if not defined FREE_GB goto error_disk
if %FREE_GB% LSS 15 goto error_disk

echo Installation de Visual Studio Build Tools...

winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --silent --accept-package-agreements --accept-source-agreements --override "--wait --quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"

REM Nouvelle verification
set "VS_PATH="

if exist "%VSWHERE%" (
    for /f "usebackq delims=" %%A in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VS_PATH=%%A"
)

if not defined VS_PATH goto error_vs

:vs_ready
echo Outils C++ : OK

REM ============================================
REM 5 - ENVIRONNEMENT PYTHON
REM ============================================

echo.
echo [5/8] Creation de l'environnement Python...

if not exist ".venv\Scripts\python.exe" (
    py -3.14 -m venv .venv
    if errorlevel 1 goto error
)

call ".venv\Scripts\activate.bat"

python --version

REM ============================================
REM 6 - DEPENDANCES PYTHON
REM ============================================

echo.
echo [6/8] Installation des dependances Python...

python -m pip install --upgrade pip
if errorlevel 1 goto error

python -m pip install -r requirements.txt
if errorlevel 1 goto error

REM ============================================
REM 7 - VERIFICATION DU SERVEUR RUST
REM ============================================

echo.
echo [7/8] Verification du serveur Rust...

if not exist "server_rust\Cargo.toml" (
    echo ERREUR : server_rust\Cargo.toml introuvable.
    goto error
)

if not exist "server_rust\Cargo.lock" (
    echo ERREUR : Cargo.lock introuvable.
    goto error
)

REM ============================================
REM 8 - COMPILATION
REM ============================================

echo.
echo [8/8] Compilation du serveur Rust...

cargo build --release --locked --manifest-path server_rust\Cargo.toml

if errorlevel 1 goto error_compile

REM ============================================
REM INSTALLATION TERMINEE
REM ============================================

echo.
echo ============================================
echo       INSTALLATION TERMINEE !
echo ============================================
echo.
echo Python 3.14 : OK
echo Git : OK
echo Rust et Cargo : OK
echo Visual Studio C++ : OK
echo Environnement Python : OK
echo Dependances : OK
echo Serveur Rust : OK
echo.

if not exist "start.ps1" (
    echo ATTENTION : start.ps1 introuvable.
    goto finish
)

choice /C ON /N /M "Lancer The Last Signal maintenant ? (O/N) : "

if errorlevel 2 goto finish

echo.
echo Lancement du jeu...

powershell -NoProfile -ExecutionPolicy Bypass -File ".\start.ps1"

goto finish

REM ============================================
REM GESTION DES ERREURS
REM ============================================

:error_python
echo.
echo ERREUR : Python 3.14 est introuvable.
goto error

:error_git
echo.
echo ERREUR : Git est introuvable.
goto error

:error_rust
echo.
echo ERREUR : installation ou reparation de Rust impossible.
echo Verifiez votre connexion Internet et Rustup.
goto error

:error_disk
echo.
echo ERREUR : espace disque insuffisant.
echo Au moins 15 Go libres sont recommandes.
goto error

:error_vs
echo.
echo ERREUR : Visual Studio C++ n'est pas correctement installe.
goto error

:error_compile
echo.
echo ERREUR : compilation du serveur Rust impossible.
echo Consultez les messages Cargo ci-dessus.
goto error

:error
echo.
echo ============================================
echo       ERREUR DURANT L'INSTALLATION
echo ============================================
echo.
echo Corrigez le probleme puis relancez le BAT.
echo.
pause
exit /b 1

:finish
echo.
echo Installation terminee.
pause
exit /b 0
