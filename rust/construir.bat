@echo off
rem Arma Linko.exe (antes IdentificarEquipo2, la version en Rust de Identificar equipo), corre las pruebas y copia el .exe al
rem proyecto, junto a la carpeta muestras (ahi usa esa base y guarda en muestras\campo, igual que la version Python).
rem
rem Se compila en %LOCALAPPDATA%\identificar-equipo-target y con el perfil de prueba (con el codigo del programa
rem optimizado): en esta PC el antivirus borra los scripts de armado nuevos, y el perfil release los genera de nuevo.
cd /d "%~dp0"
set CARGO_TARGET_DIR=%LOCALAPPDATA%\identificar-equipo-target
cargo build
if errorlevel 1 goto error
cargo test
if errorlevel 1 goto error
copy /y "%CARGO_TARGET_DIR%\debug\Linko.exe" "..\Linko.exe"
echo.
echo Listo: ..\Linko.exe
pause
exit /b 0
:error
echo.
echo No se pudo armar o fallaron las pruebas. Si dice "Acceso denegado", el antivirus borro un archivo de la compilacion.
pause
exit /b 1
