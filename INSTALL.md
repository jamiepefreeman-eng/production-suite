# Installing Production Control

Download the newest installer from the project's **GitHub → Releases** page,
under "Assets". You don't need any other software.

## Mac (Apple Silicon or Intel, macOS 10.15 or newer)
1. Download the file ending in **-mac.pkg** and double-click it.
2. macOS says it "can't verify" the installer. That's because it isn't registered
   with Apple yet (see the note at the bottom). Click **Done**, then:
   * Open **System Settings → Privacy & Security**, scroll down, and click **Open Anyway** next to the installer.
   * Enter your password if asked.
3. Click **Continue** and **Install**. Production Control goes straight into **Applications**
   and opens normally from there (Launchpad, Spotlight or the Applications folder).

**Video inputs (capture cards / cameras):** the first time you add one, macOS asks
“Production Control would like to access the camera” — click **Allow**. If you clicked
Don't Allow, turn it on in **System Settings → Privacy & Security → Camera**.

## Windows 10 / 11
1. Download the file ending in **-setup.exe** and run it.
2. If a blue "Windows protected your PC" box appears, click **More info → Run anyway**.
3. Click through the installer. Production Control appears in the Start menu.

## Updating
Download the newer installer and install it over the old one. Your show files are kept.

**The app used to be called "Production Suite"** (up to v0.27). From v0.28 it installs as
**Production Control**, next to the old one. Your settings, speech models and CCLI log carry over.
Then remove the old copy: on a Mac drag **Production Suite** from Applications to the Trash; on
Windows open **Settings → Apps**, find **Production Suite** and choose **Uninstall**.

---
**About those warnings:** they appear because the app isn't code-signed yet.
Removing them costs money: an Apple Developer account is US$99 a year, and a
Windows signing certificate is roughly US$100–400 a year, or less through
Azure Trusted Signing. Once you have those, the build can sign the installers
automatically, and both warnings go away.
