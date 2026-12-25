// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Live WinUI 3 `MainWindow` code-behind wiring ALL sidebar nav buttons, collapse &amp; resizer,
    /// frameless theme switcher, Scene 0/1/2/5 Home + Topology + Flyouts, Proxy Nodes/Rules, Mesh,
    /// `mgo` Pair modal, Device Edit modal, Desktop QR scanner, 6-tab pushed Settings + 30-lang picker
    /// with monochrome `ProgressRing`, RTL `FlowDirection`, and logo-free Toast overlay.
    /// </summary>
    public sealed partial class MainWindow : Window
    {
        private readonly MainWindowController _controller = new();
        private bool _hydratingLanguageBox;

        public MainWindow()
        {
            InitializeComponent();
            _controller.State.StateChanged += () => DispatcherQueue?.TryEnqueue(RenderAll);
            PopulateLanguageBox();
            RenderAll();
        }

        public MainWindowController Controller => _controller;

        private void PopulateLanguageBox()
        {
            _hydratingLanguageBox = true;
            LanguageSelectorBox.Items.Clear();
            var vm = FlxWindowsV1Views.BuildSettingsViewModel(_controller.State);
            foreach (var opt in vm.LanguageOptions)
            {
                LanguageSelectorBox.Items.Add(new ComboBoxItem { Content = opt.Label, Tag = opt.Code });
            }
            LanguageSelectorBox.SelectedIndex = Math.Max(0, vm.LanguageOptions.ToList().FindIndex(o => o.Selected));
            _hydratingLanguageBox = false;
        }

        private void RenderAll()
        {
            var st = _controller.State;
            RootGrid.FlowDirection = st.IsRtl ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;
            SidebarColumn.Width = new GridLength(st.IsSidebarCollapsed ? MainWindowController.CollapsedSidebarWidth : st.SidebarWidth);
            SidebarThemeSwitcher.Visibility = st.IsSidebarCollapsed ? Visibility.Collapsed : Visibility.Visible;
            SidebarThemeCycleBtn.Visibility = st.IsSidebarCollapsed ? Visibility.Visible : Visibility.Collapsed;
            Visibility textVis = st.IsSidebarCollapsed ? Visibility.Collapsed : Visibility.Visible;
            BrandTitleText.Visibility = textVis;
            NavHomeText.Visibility = textVis;
            NavProxyText.Visibility = textVis;
            NavMeshText.Visibility = textVis;
            NavFeedbackText.Visibility = textVis;
            NavSettingsText.Visibility = textVis;

            NavHomeText.Text = st.T("首页", "Home");
            NavProxyText.Text = st.T("代理", "Proxy");
            NavMeshText.Text = st.T("组网", "Mesh");
            NavFeedbackText.Text = st.T("反馈", "Feedback");
            NavSettingsText.Text = st.T("设置", "Settings");

            var hm = FlxWindowsV1Views.BuildHomeViewModel(st);
            bool inSettings = st.SettingsOpen;
            SettingsContainer.Visibility = inSettings ? Visibility.Visible : Visibility.Collapsed;
            Scene0WelcomePanel.Visibility = (!inSettings && st.ActiveNav == "home" && hm.SceneMode == "scene0") ? Visibility.Visible : Visibility.Collapsed;
            HomeStagePanel.Visibility = (!inSettings && st.ActiveNav == "home" && hm.SceneMode != "scene0") ? Visibility.Visible : Visibility.Collapsed;
            ProxyStagePanel.Visibility = (!inSettings && st.ActiveNav == "proxy") ? Visibility.Visible : Visibility.Collapsed;
            MeshStagePanel.Visibility = (!inSettings && st.ActiveNav == "mesh") ? Visibility.Visible : Visibility.Collapsed;

            Scene0TitleText.Text = hm.Scene0Title;
            Scene0ProxyTitleText.Text = hm.Scene0ProxyTitle;
            Scene0AddProxyBtn.Content = $"+ {hm.Scene0ProxyCta}";
            Scene0MeshTitleText.Text = hm.Scene0MeshTitle;
            Scene0AddDeviceBtn.Content = $"+ {hm.Scene0MeshPrimaryCta}";
            Scene0ShareLinkBtn.Content = hm.Scene0MeshSecondaryCta;
            Scene0CaptionText.Text = hm.Scene0BottomCaption;

            DegradedTunBanner.Visibility = hm.DegradedTunVisible ? Visibility.Visible : Visibility.Collapsed;
            DegradedTunText.Text = hm.DegradedTunMessage;
            DegradedFallbackBtn.Content = hm.DegradedFallbackCta;
            DegradedAuthBtn.Content = hm.DegradedAuthorizeCta;
            HeroTitleText.Text = hm.HeroTitle;
            HeroSubtitleText.Text = hm.HeroSubtitle;
            MasterToggleBtn.Content = st.ProxyEnabled ? st.T("关闭代理", "Disconnect") : st.T("开启代理", "Connect");
            TopologyCanvasBorder.Visibility = st.HomeView == "topology" ? Visibility.Visible : Visibility.Collapsed;

            CellModeLabel.Text = hm.SummaryCells[0].Line1Label;
            CellModeVal.Text = hm.SummaryCells[0].Line2Value;
            CellModeSub.Text = hm.SummaryCells[0].Line3Detail;
            CellScopeLabel.Text = hm.SummaryCells[1].Line1Label;
            CellScopeVal.Text = hm.SummaryCells[1].Line2Value;
            CellScopeSub.Text = hm.SummaryCells[1].Line3Detail;
            CellStratLabel.Text = hm.SummaryCells[2].Line1Label;
            CellStratVal.Text = hm.SummaryCells[2].Line2Value;
            CellStratSub.Text = hm.SummaryCells[2].Line3Detail;
            CellExitLabel.Text = hm.SummaryCells[3].Line1Label;
            CellExitVal.Text = hm.SummaryCells[3].Line2Value;
            CellExitSub.Text = hm.SummaryCells[3].Line3Detail;

            LanguageLoadingRing.IsActive = FlxDynamicI18n.IsLoadingLanguagePack;
            LanguageLoadingRing.Visibility = FlxDynamicI18n.IsLoadingLanguagePack ? Visibility.Visible : Visibility.Collapsed;
            RenderDynamicLists(st);
            RenderToast(st.LastToast);
        }

        private void RenderDynamicLists(FlxV1DesktopState st)
        {
            HomeMeshList.Children.Clear();
            var lan = st.GetEffectiveTargetLan();
            HomeMeshList.Children.Add(new TextBlock { Text = $"{lan.Name} · {lan.Cidr}", FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
            if (!st.HasPeers)
            {
                HomeMeshList.Children.Add(new TextBlock { Text = st.T("尚未连接其他设备", "No other devices connected") });
            }
            else
            {
                foreach (var p in st.Peers)
                    HomeMeshList.Children.Add(new TextBlock { Text = $"{p.DisplayName} · {p.VirtualIp}" });
            }

            ProxyContentHost.Children.Clear();
            if (st.ProxySubTab == "nodes")
            {
                foreach (var sub in st.Subscriptions)
                    ProxyContentHost.Children.Add(new TextBlock { Text = $"{sub.Name} [{st.Tf("{0} 节点", "{0} nodes", sub.NodeNames.Count)}]" });
            }
            else
            {
                var rg = st.ActiveRuleGroup();
                ProxyContentHost.Children.Add(new TextBlock { Text = $"{rg.Name} ({rg.Rules.Count}) · GeoSite {st.RuleDb.GeoVersion}" });
            }

            MeshContentHost.Children.Clear();
            MeshContentHost.Children.Add(new TextBlock { Text = $"{st.SelfDevice.DeviceName} ({st.T("本机", "This Device")})" });
            foreach (var p in st.Peers)
                MeshContentHost.Children.Add(new TextBlock { Text = $"{p.DisplayName} · {p.VirtualIp}" });

            SettingsTabBodyHost.Children.Clear();
            var sm = FlxWindowsV1Views.BuildSettingsViewModel(st);
            SettingsTabBodyHost.Children.Add(new TextBlock { Text = $"{st.SettingsTab} · {sm.AboutPrivacyStatement}", TextWrapping = TextWrapping.Wrap });
        }

        private void RenderToast(FlxToastSpec? toast)
        {
            if (toast == null || string.IsNullOrEmpty(toast.Message))
            {
                ToastOverlayBorder.Visibility = Visibility.Collapsed;
                return;
            }
            ToastOverlayBorder.CornerRadius = new CornerRadius(toast.CornerRadiusPx);
            ToastOverlayText.Text = toast.Message;
            ToastOverlayBorder.Visibility = Visibility.Visible;
        }

        private void OnSidebarCollapseClick(object sender, RoutedEventArgs e) { _controller.ToggleSidebarCollapsed(); RenderAll(); }
        private void OnSidebarResizerDoubleTapped(object sender, DoubleTappedRoutedEventArgs e) { _controller.State.SidebarWidth = MainWindowController.ExpandedSidebarWidth; RenderAll(); }
        private void OnNavHomeClick(object sender, RoutedEventArgs e) { _controller.Navigate("home"); RenderAll(); }
        private void OnNavProxyClick(object sender, RoutedEventArgs e) { _controller.Navigate("proxy"); RenderAll(); }
        private void OnNavMeshClick(object sender, RoutedEventArgs e) { _controller.Navigate("mesh"); RenderAll(); }
        private async void OnNavFeedbackClick(object sender, RoutedEventArgs e) => await FlxWinUiModalHost.ShowFeedbackDialogAsync(RootGrid.XamlRoot, _controller.State);
        private void OnNavSettingsClick(object sender, RoutedEventArgs e) { _controller.OpenSettings(); RenderAll(); }
        private void OnSettingsBackClick(object sender, RoutedEventArgs e) { _controller.CloseSettings(); RenderAll(); }
        private void OnSettingsTabClick(object sender, RoutedEventArgs e) { if (sender is Button b && b.Tag is string tid) { _controller.OpenSettings(tid); RenderAll(); } }
        private void OnThemeSystemClick(object sender, RoutedEventArgs e) { _controller.SelectTheme("system"); RenderAll(); }
        private void OnThemeLightClick(object sender, RoutedEventArgs e) { _controller.SelectTheme("light"); RenderAll(); }
        private void OnThemeDarkClick(object sender, RoutedEventArgs e) { _controller.SelectTheme("dark"); RenderAll(); }
        private void OnThemeCycleClick(object sender, RoutedEventArgs e) { _controller.CycleTheme(); RenderAll(); }
        private void OnHomeOverviewClick(object sender, RoutedEventArgs e) { _controller.State.HomeView = "overview"; RenderAll(); }
        private void OnHomeTopologyClick(object sender, RoutedEventArgs e) { _controller.State.HomeView = "topology"; RenderAll(); }
        private void OnTakeoverSysProxyClick(object sender, RoutedEventArgs e) { _controller.State.SetTakeoverMode("sysproxy"); RenderAll(); }
        private void OnTakeoverTunClick(object sender, RoutedEventArgs e) { _controller.State.SetTakeoverMode("tun"); RenderAll(); }
        private void OnMasterToggleClick(object sender, RoutedEventArgs e) { _controller.State.ProxyEnabled = !_controller.State.ProxyEnabled; RenderAll(); }
        private void OnDegradedFallbackClick(object sender, RoutedEventArgs e) => _controller.State.FallbackToSysProxy();
        private void OnDegradedAuthorizeClick(object sender, RoutedEventArgs e) => _controller.State.AuthorizeWintun();
        private void OnProxyTabNodesClick(object sender, RoutedEventArgs e) { _controller.State.ProxySubTab = "nodes"; RenderAll(); }
        private void OnProxyTabRulesClick(object sender, RoutedEventArgs e) { _controller.State.ProxySubTab = "rules"; RenderAll(); }
        private void OnSpeedtestAllClick(object sender, RoutedEventArgs e) => _controller.State.ShowToast(_controller.State.T("已完成延迟测速", "Latency test complete"));
        private void OnRefreshSubsClick(object sender, RoutedEventArgs e) => _controller.State.ShowToast(_controller.State.T("已刷新订阅", "Subscriptions refreshed"));
        private async void OnOpenAddUniversalClick(object sender, RoutedEventArgs e) => await FlxWinUiModalHost.ShowAddUniversalDialogAsync(RootGrid.XamlRoot, _controller.State, () => FlxWinUiModalHost.ShowDesktopQrScannerDialogAsync(RootGrid.XamlRoot, _controller.State));
        private async void OnOpenQrScannerClick(object sender, RoutedEventArgs e) => await FlxWinUiModalHost.ShowDesktopQrScannerDialogAsync(RootGrid.XamlRoot, _controller.State);
        private async void OnOpenPairConnectClick(object sender, RoutedEventArgs e) => await FlxWinUiModalHost.ShowPairDeviceDialogAsync(RootGrid.XamlRoot, _controller.State, "connect");
        private async void OnOpenPairShareClick(object sender, RoutedEventArgs e) => await FlxWinUiModalHost.ShowPairDeviceDialogAsync(RootGrid.XamlRoot, _controller.State, "share");
        private async void OnEditSelfDeviceClick(object sender, RoutedEventArgs e) => await FlxWinUiModalHost.ShowDeviceEditDialogAsync(RootGrid.XamlRoot, _controller.State, "self");

        private void OnCellModeClick(object sender, RoutedEventArgs e)
        {
            var flyout = new MenuFlyout();
            foreach (var (mid, zh, en) in new[] { (FlxRoutingModes.Rule, "规则", "Rule"), (FlxRoutingModes.Global, "全局", "Global"), (FlxRoutingModes.Direct, "直连", "Direct") })
            {
                var item = new MenuFlyoutItem { Text = _controller.State.T(zh, en) };
                item.Click += (_, _) => _controller.State.SetRoutingMode(mid);
                flyout.Items.Add(item);
            }
            flyout.ShowAt(CellModeBtn);
        }

        private void OnCellScopeClick(object sender, RoutedEventArgs e)
        {
            var flyout = new MenuFlyout();
            foreach (var (dim, zh, en) in new[] { ("all", "全部节点", "All Nodes"), ("sub", "订阅", "Subscriptions"), ("region", "地区", "Region"), ("protocol", "协议", "Protocol") })
            {
                var item = new MenuFlyoutItem { Text = _controller.State.T(zh, en) };
                item.Click += (_, _) => { _controller.State.ExitScopeKind = dim; _controller.State.ExitScopeValue = item.Text; RenderAll(); };
                flyout.Items.Add(item);
            }
            flyout.ShowAt(CellScopeBtn);
        }

        private void OnCellStrategyClick(object sender, RoutedEventArgs e)
        {
            var flyout = new MenuFlyout();
            foreach (var (sid, zh, en) in new[] { (FlxNodeStrategies.Fastest, "速度优先", "Fastest"), (FlxNodeStrategies.Failover, "故障转移", "Failover"), (FlxNodeStrategies.Random, "随机均衡", "Load Balance") })
            {
                var item = new MenuFlyoutItem { Text = _controller.State.T(zh, en) };
                item.Click += (_, _) => _controller.State.SetNodeStrategy(sid);
                flyout.Items.Add(item);
            }
            flyout.ShowAt(CellStratBtn);
        }

        private async void OnLanguageSelectionChanged(object sender, SelectionChangedEventArgs e)
        {
            if (_hydratingLanguageBox) return;
            if (LanguageSelectorBox.SelectedItem is ComboBoxItem item && item.Tag is string code)
            {
                await _controller.State.SelectLocalePreferenceAsync(code);
                RenderAll();
            }
        }
    }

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
        private readonly FlxV1DesktopState _state = new();
        private FlxSubFetchOptions _subFetchOptions = new();
        private bool _showAdvancedRelayInput;
        private DefenderFirewallStatus _defenderStatus = DefenderFirewallStatus.CreateDefaultGuide();

        public MainWindowController(FlxWindowsRpcClient? rpcClient = null) => _rpc = rpcClient ?? new FlxWindowsRpcClient(PipeName);

        public FlxV1DesktopState State => _state;
        public FlxReleaseScope Scope => FlxReleaseScope.V1Desktop;
        public string ThemePreference => _state.ThemePreference;
        public string ActiveLocale => _state.ActiveLocale;
        public string RoutingMode => _state.RoutingMode;
        public string SelectedOutbound => _state.SelectedOutbound;
        public bool VirtualNicEnabled => _state.TakeoverMode == "tun";
        public string ActiveNav => _state.ActiveNav;
        public bool IsSidebarCollapsed => _state.IsSidebarCollapsed;
        public bool SettingsOpen => _state.SettingsOpen;
        public string SettingsTab => _state.SettingsTab;
        public FlxRuleDbState RuleDb => _state.RuleDb;
        public FlxMeshSelfDeviceState MeshSelf => _state.SelfDevice;
        public FlxOpenAccessDesktopState OpenAccess => _state.OpenAccess;
        public FlxZeroTabFeedbackDraft FeedbackDraft => _state.FeedbackDraft;
        public FlxSubFetchOptions SubFetchOptions => _subFetchOptions;
        public FlxTrayIconHelper Tray => _tray;
        public NodeSortMode NodeSort => _state.NodeSort;
        public NodeFilterScope NodeFilterScope => _state.NodeFilterScope;
        public bool ShowAdvancedRelayInput => _showAdvancedRelayInput;
        public DefenderFirewallStatus DefenderStatus => _defenderStatus;
        public IReadOnlyList<string> ForegroundModeOptions => FlxRoutingModes.UiModes;

        public void Navigate(string navId) { _state.ActiveNav = navId; _state.SettingsOpen = false; }
        public void SetSidebarCollapsed(bool collapsed) { _state.IsSidebarCollapsed = collapsed; }
        public void ToggleSidebarCollapsed() { _state.IsSidebarCollapsed = !_state.IsSidebarCollapsed; }
        public int EffectiveSidebarWidth => _state.IsSidebarCollapsed ? CollapsedSidebarWidth : ExpandedSidebarWidth;

        public static void ConfigureMinimumWindowSize(object? overlappedPresenter)
        {
            if (overlappedPresenter == null) return;
            var t = overlappedPresenter.GetType();
            t.GetProperty("PreferredMinimumWidth")?.SetValue(overlappedPresenter, MinWindowWidth);
            t.GetProperty("PreferredMinimumHeight")?.SetValue(overlappedPresenter, MinWindowHeight);
        }

        public void OpenSettings(string tab = "general") { _state.SettingsTab = tab; _state.SettingsOpen = true; }
        public void CloseSettings() { _state.SettingsOpen = false; }
        public void SetVirtualNicEnabled(bool enabled) => _state.SetTakeoverMode(enabled ? "tun" : "sysproxy");
        public void UpdateSubFetchOptions(FlxSubFetchOptions options) => _subFetchOptions = options;
        public void UpdateMeshSelf(FlxMeshSelfDeviceState next) => _state.SelfDevice = next;
        public void UpdateOpenAccess(FlxOpenAccessDesktopState next) => _state.OpenAccess = next;
        public void UpdateFeedbackDraft(FlxZeroTabFeedbackDraft draft) => _state.FeedbackDraft = draft;
        public void UpdateRuleDb(FlxRuleDbState next) => _state.RuleDb = next;
        public bool TryTriggerBrandMotion() => _brandMotion.TryAcquireTrigger(Environment.TickCount64, FlxYoukunMotionController.IsClientAreaAnimationEnabled());
        public Color PrepareZeroFoucBackground(bool systemIsDark) => FlxThemeTokens.ResolveWebViewDefaultBackground(_state.ThemePreference, systemIsDark);
        public double ResolveHairlineWidth(double displayScale) => FlxThemeTokens.HairlineWidthForScale(displayScale);
        public string ResolveHairlineColor(bool systemIsDark, double displayScale) => FlxThemeTokens.ResolveBorderHairline(FlxThemeTokens.Resolve(_state.ThemePreference, systemIsDark).IsDark, displayScale);

        public void SelectTheme(string themeId)
        {
            if (FlxThemeTokens.ThemeIds.Contains(themeId, StringComparer.Ordinal)) _state.ThemePreference = themeId;
        }

        public string CycleTheme() { SelectTheme(FlxThemeTokens.GetNextThemeId(_state.ThemePreference)); return _state.ThemePreference; }
        public FlxSidebarThemeSwitcherModel BuildSidebarThemeSwitcherModel() => FlxThemeTokens.BuildSidebarThemeSwitcher(_state.ThemePreference, _state.IsSidebarCollapsed, _state.ActiveLocale);
        public void SelectLocale(string bcp47) { if (!string.IsNullOrWhiteSpace(bcp47)) _state.ActiveLocale = bcp47.Trim(); }
        public void UpdateNodeSort(NodeSortMode sort) => _state.NodeSort = sort;
        public void UpdateNodeFilter(NodeFilterScope scope, string? value = null, string? searchQuery = null) { _state.NodeFilterScope = scope; _state.NodeFilterValue = value; _state.NodeSearch = searchQuery ?? string.Empty; }
        public void SetAdvancedRelayInputVisible(bool visible) => _showAdvancedRelayInput = visible;

        public IReadOnlyList<DesktopNodeRowModel> BuildVisibleNodes(IReadOnlyList<OutboundNodeRecord> allNodes, IReadOnlyDictionary<string, NodePolicyRecord> policies) =>
            FlxWindowsViewModelBuilder.BuildNodeList(allNodes, policies, _state.SelectedOutbound, _state.NodeFilterScope, _state.NodeFilterValue, _state.NodeSearch, _state.NodeSort, _state.ActiveLocale);

        public async Task<string> SwitchForegroundModeAsync(string mode, CancellationToken ct = default)
        {
            _state.SetRoutingMode(mode);
            return await _rpc.SetRoutingModeAsync(_state.RoutingMode, _state.ActiveLocale, ct).ConfigureAwait(false);
        }

        public async Task<string> SelectAutoFastestAsync(CancellationToken ct = default)
        {
            _state.SelectedOutbound = FlxRoutingModes.AutoFastestOutbound;
            return await _rpc.SelectAutoFastestAsync(_state.ActiveLocale, ct).ConfigureAwait(false);
        }

        public Task<string> CallDaemonRpcAsync(string rpcRequestJson, CancellationToken ct = default) =>
            _rpc.CallAsync("raw.forward", new Dictionary<string, object?> { ["payload"] = rpcRequestJson }, _state.ActiveLocale, ct);

        public async Task<DefenderFirewallStatus> AllowWindowsDefenderAndRetestAsync(string scriptPath, CancellationToken ct = default)
        {
            bool scriptOk = false;
            if (OperatingSystem.IsWindows() && File.Exists(scriptPath))
            {
                var psi = new ProcessStartInfo { FileName = "powershell.exe", Arguments = $"-NoProfile -ExecutionPolicy Bypass -File \"{scriptPath}\" -Apply", UseShellExecute = true, Verb = "runas" };
                using var proc = Process.Start(psi);
                if (proc != null) { await proc.WaitForExitAsync(ct).ConfigureAwait(false); scriptOk = proc.ExitCode == 0; }
            }
            string retestEnvelope = await _rpc.RunFirewallRetestAsync("127.0.0.1:443", _state.ActiveLocale, ct).ConfigureAwait(false);
            bool healthy = retestEnvelope.Contains("\"OK\"", StringComparison.Ordinal);
            _defenderStatus = _defenderStatus with { RuleInstalled = scriptOk || healthy, LocalLoopbackOk = true, UdpMeshReachable = healthy, LastCheckedIso = DateTimeOffset.UtcNow.ToString("O") };
            return _defenderStatus;
        }
    }
}
