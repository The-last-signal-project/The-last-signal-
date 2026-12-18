# THE LAST SIGNAL V1
## Windows Installation Guide

Welcome to **The Last Signal**!

This guide will walk you through downloading, installing, and launching the game on Windows.

---

## 1. System Requirements

Before getting started, make sure you have:

- Windows 10 or Windows 11 (64-bit).
- An Internet connection.
- Several GB of available disk space.
- Administrator privileges.
- `winget` (Windows Package Manager).

> **Warning:** Installing Visual Studio Build Tools may require several GB of disk space and a Windows restart.

---

## 2. Downloading the Project

1. Visit the official repository:  
   https://github.com/The-last-signal-project/The-last-signal-

2. Click the **Code** button.
3. Select **Download ZIP**.
4. Extract the downloaded archive into a folder of your choice.
5. Open the project folder.

You should find the following files and folders:

```text
The-last-signal/
├── client_python/
├── server_rust/
├── requirements.txt
├── start.ps1
└── install_windows.bat
```

---

## 3. Installing Dependencies

The project includes an automatic Windows installer.

1. Open the project folder.
2. Locate `install_windows.bat`.
3. Right-click the file.
4. Select **Run as administrator**.
5. Allow installations if Windows asks for permission.
6. Wait until the installation is complete.

The installer handles:

- **Python 3.14**: runtime environment for the game client.
- **Rust and Cargo**: server compilation.
- **Visual Studio Build Tools**: C++ build tools.
- **Git**: source code management.
- **Python dependencies**: libraries required by the game.
- **Virtual environment**: isolated dependency installation.
- **Rust server compilation**.

The installation may take several minutes.

Do not close the window while the process is running.

> If Windows needs to restart to finish installing the tools, restart your computer and then run the installer again.

---

## 4. Launching The Last Signal

Once the installation is complete, you can launch the game.

### Method 1: Using the installer

If the installer offers to launch the game, select **Yes**.

### Method 2: Manual launch

1. Open the project folder.
2. Open a PowerShell terminal in that folder.
3. Run the following command:

```powershell
powershell -ExecutionPolicy Bypass -File .\start.ps1
```

The script starts the local server and then launches the game client.

---

## 5. Troubleshooting

### Python not found

Restart Windows and run the installer again.

### Rust or Cargo not found

Make sure Rust is installed. If necessary, restart your computer and run the installer again.

### C++ compilation error

Make sure Visual Studio Build Tools are installed with the **Desktop development with C++** workload.

### The game does not start

Make sure the dependencies were installed successfully.

Check the messages displayed in the terminal to identify the error.

If the problem persists, report it in the [Project Issues](https://github.com/The-last-signal-project/The-last-signal-/issues) section.

---

## 6. About V1

V1 is an early testing version of The Last Signal.

Some features may be incomplete or may change in future updates.

**Important:** The current launch process uses a local server. This does not mean that a public server is available.

---

## 7. Support and Community

Encountered a problem or want to report a bug?

Visit the official repository:

[The Last Signal — GitHub](https://github.com/The-last-signal-project/The-last-signal-)

You can also visit the [Issues](https://github.com/The-last-signal-project/The-last-signal-/issues) section.

---

**The Last Signal — Installation Guide V1**

*Thank you for taking part in the first tests of the project!*