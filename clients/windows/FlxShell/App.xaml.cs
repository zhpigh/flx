// SPDX-License-Identifier: Apache-2.0

using System;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// WinUI 3 Application bootstrapper for flx V1 desktop shell.
    /// Keeps `MainWindowController` and `FlxTrayIconHelper` wired cleanly across Windows x64/ARM64.
    /// </summary>
    public sealed partial class App
    {
        public MainWindowController Controller { get; } = new();
        public FlxTrayIconHelper TrayIcon { get; } = new();

        public string ResolvedTitle => "flx";
        public FlxReleaseScope Scope => FlxReleaseScope.V1Desktop;
    }
}
