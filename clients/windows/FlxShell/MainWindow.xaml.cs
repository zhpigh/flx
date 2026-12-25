// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// WinUI 3 / WebView2 zero-FOUC desktop host controller aligned with flx Wave 18B:
    /// - Sets `DefaultBackgroundColor` synchronously before first paint (0ms FOUC).
    /// - Communicates with `FlxDaemon` over `\\.\pipe\flx-daemon` (with AF_UNIX UDS fallback).
    /// - Exposes pure 2-mode foreground switch (`rule` | `global`), pinned `auto:fastest` exit,
    ///   decoupled sort/filter, 4-layer rules + per-node policy, permanent device pairing with
    ///   hidden relay input, 3-state device lifecycle, subscription sovereignty, and 1-click
    ///   Windows Defender allow + automatic retest.
    /// </summary>
    public sealed class MainWindowController
    {
        public const string PipeName = "flx-daemon";
        public const int MinWindowWidth = 780;
        public const int MinWindowHeight = 520;
        public const int ExpandedSidebarWidth = 156;
        public const int CollapsedSidebarWidth = 72;

        private readonly FlxWindowsRpcClient _rpc;
        private readonly FlxYoukunMotionController _brandMotion = new();
        private readonly FlxTrayIconHelper _tray = new();
        private string _persistedThemePreference = "system";
        private string _activeLocale = "system";
        private string _routingMode = FlxRoutingModes.Rule;
        private string _selectedOutbound = FlxRoutingModes.AutoFastestOutbound;
        private bool _virtualNicEnabled = true;
        private string _activeNav = "home";
        private bool _isSidebarCollapsed;
        private bool _settingsOpen;
        private string _settingsTab = "general";
        private FlxRuleDbState _ruleDb = FlxRuleDbState.CreateDefault();
        private FlxMeshSelfDeviceState _meshSelf = FlxMeshSelfDeviceState.CreateDefault();
        private FlxOpenAccessDesktopState _openAccess = FlxOpenAccessDesktopState.CreateDefault();
        private FlxZeroTabFeedbackDraft _feedbackDraft = FlxZeroTabFeedbackDraft.Empty();
        private FlxSubFetchOptions _subFetchOptions = new();
        private NodeSortMode _nodeSort = NodeSortMode.Default;
        private NodeFilterScope _nodeFilterScope = NodeFilterScope.All;
        private string? _nodeFilterValue;
        private string? _nodeSearchQuery;
        private bool _showAdvancedRelayInput;
        private DefenderFirewallStatus _defenderStatus = DefenderFirewallStatus.CreateDefaultGuide();

        public MainWindowController(FlxWindowsRpcClient? rpcClient = null)
        {
            _rpc = rpcClient ?? new FlxWindowsRpcClient(PipeName);
        }

        public FlxReleaseScope Scope => FlxReleaseScope.V1Desktop;
        public string ThemePreference => _persistedThemePreference;
        public string ActiveLocale => _activeLocale;
        public string RoutingMode => _routingMode;
        public string SelectedOutbound => _selectedOutbound;
        public bool VirtualNicEnabled => _virtualNicEnabled;
        public string ActiveNav => _activeNav;
        public bool IsSidebarCollapsed => _isSidebarCollapsed;
        public bool SettingsOpen => _settingsOpen;
        public string SettingsTab => _settingsTab;
        public FlxRuleDbState RuleDb => _ruleDb;
        public FlxMeshSelfDeviceState MeshSelf => _meshSelf;
        public FlxOpenAccessDesktopState OpenAccess => _openAccess;
        public FlxZeroTabFeedbackDraft FeedbackDraft => _feedbackDraft;
        public FlxSubFetchOptions SubFetchOptions => _subFetchOptions;
        public FlxTrayIconHelper Tray => _tray;
        public NodeSortMode NodeSort => _nodeSort;
        public NodeFilterScope NodeFilterScope => _nodeFilterScope;
        public bool ShowAdvancedRelayInput => _showAdvancedRelayInput;
        public DefenderFirewallStatus DefenderStatus => _defenderStatus;
        public IReadOnlyList<string> ForegroundModeOptions => FlxRoutingModes.UiModes;

        public void Navigate(string navId) { _activeNav = navId; _settingsOpen = false; }
        public void SetSidebarCollapsed(bool collapsed) { _isSidebarCollapsed = collapsed; }
        public void ToggleSidebarCollapsed() { _isSidebarCollapsed = !_isSidebarCollapsed; }
        public int EffectiveSidebarWidth => _isSidebarCollapsed ? CollapsedSidebarWidth : ExpandedSidebarWidth;

        /// <summary>
        /// Enforces minimum window bounds (`780 × 520`) on WinUI 3 `AppWindow.Presenter` (`OverlappedPresenter`).
        /// </summary>
        public static void ConfigureMinimumWindowSize(object? overlappedPresenter)
        {
            if (overlappedPresenter == null) return;
            var t = overlappedPresenter.GetType();
            t.GetProperty("PreferredMinimumWidth")?.SetValue(overlappedPresenter, MinWindowWidth);
            t.GetProperty("PreferredMinimumHeight")?.SetValue(overlappedPresenter, MinWindowHeight);
        }
        public void OpenSettings(string tab = "general") { _settingsTab = tab; _settingsOpen = true; }
        public void CloseSettings() { _settingsOpen = false; }
        public void SetVirtualNicEnabled(bool enabled) { _virtualNicEnabled = enabled; }
        public void UpdateSubFetchOptions(FlxSubFetchOptions options) { _subFetchOptions = options; }
        public void UpdateMeshSelf(FlxMeshSelfDeviceState next) { _meshSelf = next; }
        public void UpdateOpenAccess(FlxOpenAccessDesktopState next) { _openAccess = next; }
        public void UpdateFeedbackDraft(FlxZeroTabFeedbackDraft draft) { _feedbackDraft = draft; }
        public void UpdateRuleDb(FlxRuleDbState next) { _ruleDb = next; }

        public bool TryTriggerBrandMotion() =>
            _brandMotion.TryAcquireTrigger(Environment.TickCount64, FlxYoukunMotionController.IsClientAreaAnimationEnabled());

        public Color PrepareZeroFoucBackground(bool systemIsDark) =>
            FlxThemeTokens.ResolveWebViewDefaultBackground(_persistedThemePreference, systemIsDark);

        public double ResolveHairlineWidth(double displayScale) =>
            FlxThemeTokens.HairlineWidthForScale(displayScale);

        public string ResolveHairlineColor(bool systemIsDark, double displayScale) =>
            FlxThemeTokens.ResolveBorderHairline(FlxThemeTokens.Resolve(_persistedThemePreference, systemIsDark).IsDark, displayScale);

        public void SelectTheme(string themeId)
        {
            foreach (string allowed in FlxThemeTokens.ThemeIds)
            {
                if (string.Equals(allowed, themeId, StringComparison.Ordinal))
                {
                    _persistedThemePreference = allowed;
                    return;
                }
            }
        }

        public string CycleTheme()
        {
            string next = FlxThemeTokens.GetNextThemeId(_persistedThemePreference);
            SelectTheme(next);
            return _persistedThemePreference;
        }

        public FlxSidebarThemeSwitcherModel BuildSidebarThemeSwitcherModel() =>
            FlxThemeTokens.BuildSidebarThemeSwitcher(_persistedThemePreference, _isSidebarCollapsed, _activeLocale);

        public void SelectLocale(string bcp47)
        {
            if (!string.IsNullOrWhiteSpace(bcp47))
            {
                _activeLocale = bcp47.Trim();
            }
        }

        public void UpdateNodeSort(NodeSortMode sort) => _nodeSort = sort;

        public void UpdateNodeFilter(NodeFilterScope scope, string? value = null, string? searchQuery = null)
        {
            _nodeFilterScope = scope;
            _nodeFilterValue = value;
            _nodeSearchQuery = searchQuery;
        }

        public void SetAdvancedRelayInputVisible(bool visible) => _showAdvancedRelayInput = visible;

        public IReadOnlyList<DesktopNodeRowModel> BuildVisibleNodes(
            IReadOnlyList<OutboundNodeRecord> allNodes,
            IReadOnlyDictionary<string, NodePolicyRecord> policies
        ) => FlxWindowsViewModelBuilder.BuildNodeList(
            allNodes, policies, _selectedOutbound, _nodeFilterScope, _nodeFilterValue, _nodeSearchQuery, _nodeSort
        );

        public async Task<string> SwitchForegroundModeAsync(string mode, CancellationToken ct = default)
        {
            _routingMode = FlxRoutingModes.NormalizeForegroundMode(mode);
            return await _rpc.SetRoutingModeAsync(_routingMode, _activeLocale, ct).ConfigureAwait(false);
        }

        public async Task<string> SelectAutoFastestAsync(CancellationToken ct = default)
        {
            _selectedOutbound = FlxRoutingModes.AutoFastestOutbound;
            return await _rpc.SelectAutoFastestAsync(_activeLocale, ct).ConfigureAwait(false);
        }

        public Task<string> CallDaemonRpcAsync(string rpcRequestJson, CancellationToken ct = default) =>
            _rpc.CallAsync("raw.forward", new Dictionary<string, object?> { ["payload"] = rpcRequestJson }, _activeLocale, ct);

        public Task<string> ListRulesAsync(CancellationToken ct = default) => _rpc.ListRulesAsync(_activeLocale, ct);

        public Task<string> SetNodePolicyAsync(NodePolicyRecord policy, CancellationToken ct = default) =>
            _rpc.SetNodePolicyAsync(policy, _activeLocale, ct);

        public Task<string> TestRuleAsync(string target, string? appProcess = null, CancellationToken ct = default) =>
            _rpc.TestRuleAsync(target, appProcess, _activeLocale, ct);

        public Task<string> CreatePermanentPairAsync(string? customRelayUrl = null, CancellationToken ct = default) =>
            _rpc.CreatePermanentPairCodeAsync(_showAdvancedRelayInput ? customRelayUrl : null, _activeLocale, ct);

        public Task<string> RegeneratePairAsync(CancellationToken ct = default) =>
            _rpc.RegeneratePairCodeAsync(_activeLocale, ct);

        public Task<string> ApprovePeerAsync(string peerId, bool approve, CancellationToken ct = default) =>
            _rpc.ApproveFirstTimePeerAsync(peerId, approve, _activeLocale, ct);

        public Task<string> DisconnectPeerKeepRecordAsync(string peerId, CancellationToken ct = default) =>
            _rpc.DisconnectPeerKeepRecordAsync(peerId, _activeLocale, ct);

        public Task<string> ReconnectPeerAsync(string peerId, CancellationToken ct = default) =>
            _rpc.ReconnectPeerAsync(peerId, _activeLocale, ct);

        public Task<string> ForgetPeerAsync(string peerId, CancellationToken ct = default) =>
            _rpc.ForgetPeerAsync(peerId, _activeLocale, ct);

        public Task<string> DecideSubscriptionShareAsync(string requestId, SubscriptionShareDecision decision, CancellationToken ct = default) =>
            _rpc.DecideSubscriptionShareAsync(requestId, decision, _activeLocale, ct);

        public Task<string> ListCirclesAsync(CancellationToken ct = default) => _rpc.ListCirclesAsync(_activeLocale, ct);
        public Task<string> SetCircleVpnShareAsync(string circleId, VpnShareMode mode, string? targetGroupId = null, CancellationToken ct = default) =>
            _rpc.SetCircleVpnShareAsync(circleId, mode, targetGroupId, _activeLocale, ct);
        public Task<string> ListOutboundGroupsAsync(CancellationToken ct = default) => _rpc.ListGroupsAsync(_activeLocale, ct);
        public Task<string> UpsertOutboundGroupAsync(OutboundGroupRecord group, CancellationToken ct = default) =>
            _rpc.UpsertGroupAsync(group, _activeLocale, ct);
        public Task<string> GetActiveExitsAsync(CancellationToken ct = default) => _rpc.GetActiveExitsAsync(_activeLocale, ct);
        public Task<string> PreviewFeedbackAsync(FeedbackKind kind, string summary, CancellationToken ct = default) =>
            _rpc.PreviewFeedbackAsync(kind, summary, null, true, _activeLocale, ct);
        public Task<string> SubmitFeedbackAsync(FeedbackChannel channel, bool userConsented, FeedbackKind kind, string summary, CancellationToken ct = default) =>
            _rpc.SubmitFeedbackAsync(channel, userConsented, kind, summary, false, _activeLocale, ct);

        /// <summary>
        /// Triggers one-click Windows Defender firewall allowance script (`Scripts\allow-windows-defender.ps1`)
        /// and automatically runs a post-configuration connectivity retest via `heal.run`.
        /// </summary>
        public async Task<DefenderFirewallStatus> AllowWindowsDefenderAndRetestAsync(string scriptPath, CancellationToken ct = default)
        {
            bool scriptOk = false;
            if (OperatingSystem.IsWindows() && File.Exists(scriptPath))
            {
                var psi = new ProcessStartInfo
                {
                    FileName = "powershell.exe",
                    Arguments = $"-NoProfile -ExecutionPolicy Bypass -File \"{scriptPath}\" -Apply",
                    UseShellExecute = true,
                    Verb = "runas"
                };
                using var proc = Process.Start(psi);
                if (proc != null)
                {
                    await proc.WaitForExitAsync(ct).ConfigureAwait(false);
                    scriptOk = proc.ExitCode == 0;
                }
            }

            string retestEnvelope = await _rpc.RunFirewallRetestAsync("127.0.0.1:443", _activeLocale, ct).ConfigureAwait(false);
            bool healthy = retestEnvelope.Contains("\"OK\"", StringComparison.Ordinal);
            _defenderStatus = _defenderStatus with
            {
                RuleInstalled = scriptOk || healthy,
                LocalLoopbackOk = true,
                UdpMeshReachable = healthy,
                LastCheckedIso = DateTimeOffset.UtcNow.ToString("O")
            };
            return _defenderStatus;
        }
    }
}
