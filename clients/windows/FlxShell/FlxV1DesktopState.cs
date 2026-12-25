// SPDX-License-Identifier: Apache-2.0

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Closed-loop V1 Desktop state store driving Windows Home, Proxy, Mesh, Pair, Settings, Feedback,
    /// Tray Popover, 30-language i18n, RTL FlowDirection, and logo-free Toast overlay.
    /// </summary>
    public sealed class FlxV1DesktopState
    {
        private static readonly HashSet<string> RtlCodes = new(StringComparer.OrdinalIgnoreCase) { "ar", "fa", "he" };
        private static readonly Regex ShortCodeRegex = new(@"^[A-Za-z0-9]{4}-[A-Za-z0-9]{4}$", RegexOptions.Compiled);

        public string ActiveNav { get; set; } = "home";
        public string HomeView { get; set; } = "overview";
        public string ProxySubTab { get; set; } = "nodes";
        public bool SettingsOpen { get; set; }
        public string SettingsTab { get; set; } = "general";
        public string OpenAccessSubTab { get; set; } = "connect";
        public bool IsSidebarCollapsed { get; set; }
        public double SidebarWidth { get; set; } = 156;
        public string ThemePreference { get; set; } = "system";
        public string LocalePreference { get; set; } = "system";
        public string ActiveLocale { get; set; } = "en";

        public bool ProxyEnabled { get; set; }
        public string RoutingMode { get; set; } = FlxRoutingModes.Rule;
        public string NodeStrategy { get; set; } = FlxNodeStrategies.Fastest;
        public string ExitScopeKind { get; set; } = "all";
        public string ExitScopeValue { get; set; } = string.Empty;
        public string SelectedOutbound { get; set; } = FlxRoutingModes.AutoFastestOutbound;
        public string TakeoverMode { get; set; } = "sysproxy";
        public bool WintunPermissionGranted { get; set; } = true;
        public long DownBps { get; set; }
        public long UpBps { get; set; }

        public List<FlxSubscriptionRecord> Subscriptions { get; } = new();
        public List<OutboundNodeRecord> Nodes { get; } = new();
        public List<OutboundGroupRecord> CustomGroups { get; } = new();
        public NodeFilterScope NodeFilterScope { get; set; } = NodeFilterScope.All;
        public string? NodeFilterValue { get; set; }
        public NodeSortMode NodeSort { get; set; } = NodeSortMode.Default;
        public string NodeSearch { get; set; } = string.Empty;

        public List<FlxRuleGroupRecord> RuleGroups { get; } = new()
        {
            new FlxRuleGroupRecord("default", "默认规则", "builtin", new[]
            {
                new FlxRuleEntryRecord("r-direct-cn", "国内直连", new[] { "geosite:cn", "geoip:cn" }, Array.Empty<string>(), "direct"),
                new FlxRuleEntryRecord("r-proxy-ai", "AI 服务", new[] { "openai.com", "anthropic.com" }, new[] { "curl.exe" }, "proxy")
            })
        };
        public string ActiveRuleGroupId { get; set; } = "default";
        public string RuleActionFilter { get; set; } = "all";
        public string FallbackAction { get; set; } = "proxy";
        public string FallbackExit { get; set; } = FlxRoutingModes.AutoFastestOutbound;
        public string FallbackStrategy { get; set; } = FlxNodeStrategies.Fastest;
        public Dictionary<string, List<string>> AddressGroups { get; } = new() { ["工作域名"] = new() { "github.com", "gitlab.com" } };
        public Dictionary<string, List<string>> AppGroups { get; } = new() { ["开发工具"] = new() { "code.exe", "git.exe" } };
        public FlxRuleDbState RuleDb { get; set; } = FlxRuleDbState.CreateDefault();

        public List<CircleRecord> Circles { get; } = new() { CircleRecord.DefaultPersonal() };
        public string ActiveCircleId { get; set; } = "personal";
        public FlxMeshSelfDeviceState SelfDevice { get; set; } = FlxMeshSelfDeviceState.CreateDefault();
        public List<MeshPeerDevice> Peers { get; } = new();
        public List<FlxNearbyDeviceRecord> NearbyDevices { get; } = new();
        public FlxPairSessionRecord PairSession { get; set; } = FlxPairSessionRecord.CreateDefault();
        public string? EditingDeviceId { get; set; }

        public FlxGeneralDesktopPrefs GeneralPrefs { get; set; } = new();
        public FlxAdvancedDesktopPrefs AdvancedPrefs { get; set; } = new();
        public FlxOpenAccessDesktopState OpenAccess { get; set; } = FlxOpenAccessDesktopState.CreateDefault();
        public FlxZeroTabFeedbackDraft FeedbackDraft { get; set; } = FlxZeroTabFeedbackDraft.Empty();
        public List<FlxAuditLogEntry> AuditLog { get; } = new();
        public FlxToastSpec? LastToast { get; private set; }

        public event Action? StateChanged;

        public string T(string zh, string en) => FlxDynamicI18n.Translate(zh, en, ActiveLocale);
        public string Tf(string zh, string en, params object[] args)
        {
            string s = T(zh, en);
            for (int i = 0; i < args.Length; i++) s = s.Replace("{" + i + "}", args[i]?.ToString() ?? string.Empty);
            return s;
        }

        public bool IsRtl
        {
            get
            {
                string canon = FlxDynamicI18n.NormalizeConcreteCode(ActiveLocale);
                FlxDynamicLanguagePack? pack = FlxDynamicI18n.GetCachedPack(canon);
                return pack?.IsRtl ?? RtlCodes.Contains(canon);
            }
        }

        public bool HasNodes => Nodes.Any(n => !n.IsInfoPlaceholder);
        public bool HasPeers => Peers.Count > 0;

        public string SceneMode
        {
            get
            {
                if (!HasNodes && !HasPeers) return "scene0";
                if (HasNodes && !HasPeers) return "scene1";
                return !HasNodes ? "scene2" : "active";
            }
        }

        public bool DegradedTun => TakeoverMode == "tun" && !WintunPermissionGranted;

        public void Notify() => StateChanged?.Invoke();

        public FlxToastSpec ShowToast(string message)
        {
            LastToast = FlxToastSpec.Create(message);
            Notify();
            return LastToast;
        }

        public void RecordAudit(string action, string detail, string actor = "human", string status = "ok")
        {
            AuditLog.Insert(0, new FlxAuditLogEntry(
                $"aud-{AuditLog.Count + 1}",
                DateTime.Now.ToString("HH:mm:ss"),
                actor,
                action,
                detail,
                status
            ));
        }

        public (string Kind, string Hint) DetectUniversalKind(string? rawText)
        {
            string txt = (rawText ?? string.Empty).Trim();
            if (string.IsNullOrEmpty(txt)) return ("empty", string.Empty);
            string lower = txt.ToLowerInvariant();
            if (lower.StartsWith("flx://pair", StringComparison.Ordinal) || ShortCodeRegex.IsMatch(txt))
                return ("mesh_pair", T("已识别设备配对链接", "Detected device pairing link"));
            if (lower.StartsWith("http://", StringComparison.Ordinal) || lower.StartsWith("https://", StringComparison.Ordinal))
                return ("subscription", T("已识别订阅链接", "Detected subscription URL"));

            (string pfx, string lbl)[] protos =
            {
                ("vless://", "VLESS"), ("vmess://", "VMess"), ("trojan://", "Trojan"),
                ("hysteria2://", "Hysteria2"), ("hy2://", "Hysteria2"),
                ("ss://", "Shadowsocks"), ("tuic://", "TUIC"), ("wireguard://", "WireGuard")
            };
            foreach (var (pfx, lbl) in protos)
            {
                if (lower.StartsWith(pfx, StringComparison.Ordinal))
                    return ("node", Tf("已识别 {0} 节点", "Detected {0} node", lbl));
            }
            return ("unknown", string.Empty);
        }

        public (bool Ok, string Message) AddUniversal(string rawText, string? name = null)
        {
            var (kind, _) = DetectUniversalKind(rawText);
            string txt = (rawText ?? string.Empty).Trim();
            if (kind == "empty" || kind == "unknown")
                return (false, T("请输入有效的订阅链接或节点地址", "Enter a valid subscription URL or node URI"));
            if (kind == "mesh_pair")
            {
                StartSasConnect(txt, "Peer Device");
                return (true, T("已发起设备连接请求", "Device connection requested"));
            }

            bool wasScene0 = SceneMode == "scene0";
            if (kind == "subscription")
            {
                string subId = $"sub-{Subscriptions.Count + 1}";
                string subName = string.IsNullOrWhiteSpace(name) ? $"Subscription {Subscriptions.Count + 1}" : name.Trim();
                var n1 = new OutboundNodeRecord($"{subName} · HK-01", "hk.node.example", 443, "vless", "HK", subId, 38, false, false);
                var n2 = new OutboundNodeRecord($"{subName} · JP-01", "jp.node.example", 443, "hy2", "JP", subId, 54, false, false);
                Nodes.Add(n1);
                Nodes.Add(n2);
                Subscriptions.Add(new FlxSubscriptionRecord(subId, subName, txt, new[] { n1.Name, n2.Name }));
                SelectedOutbound = n1.Name;
                RecordAudit("sub.fetch", $"{subName} (2 nodes)");
            }
            else
            {
                string proto = txt.Split("://", 2)[0].ToLowerInvariant();
                string nodeName = string.IsNullOrWhiteSpace(name) ? $"{proto.ToUpperInvariant()}-{Nodes.Count + 1}" : name.Trim();
                var node = new OutboundNodeRecord(nodeName, "node.example", 443, proto, "US", "manual", 62, false, false);
                Nodes.Add(node);
                SelectedOutbound = node.Name;
                RecordAudit("node.add", node.Name);
            }

            if (wasScene0 || !ProxyEnabled) ProxyEnabled = true;
            Notify();
            return (true, T("已添加并启用代理", "Added and enabled proxy"));
        }

        public (string Id, string Name, string Cidr) GetEffectiveTargetLan()
        {
            CircleRecord? c = Circles.FirstOrDefault(x => x.CircleId == ActiveCircleId) ?? Circles.FirstOrDefault();
            if (c != null) return (c.CircleId, c.DisplayName, c.SubnetCidr);
            return ("personal", T("默认局域网", "Default LAN"), "100.64.1.0/24");
        }

        public FlxPairSessionRecord OpenPairModal(string tab = "connect")
        {
            var lan = GetEffectiveTargetLan();
            PairSession = PairSession with
            {
                ActiveTab = tab == "share" ? "share" : "connect",
                TargetLanId = lan.Id
            };
            Notify();
            return PairSession;
        }

        public FlxPairSessionRecord StartSasConnect(string targetRef, string peerName = "Peer Device")
        {
            PairSession = PairSession with
            {
                SasCode = "482 917",
                SasState = "waiting",
                SasPeerName = string.IsNullOrWhiteSpace(peerName) ? targetRef : peerName
            };
            RecordAudit("mesh.pair.request", PairSession.SasPeerName);
            Notify();
            return PairSession;
        }

        public void ResolveSas(string outcome)
        {
            if (outcome == "approved")
            {
                PairSession = PairSession with { SasState = "approved" };
                string pid = $"peer-{Peers.Count + 1}";
                string ip = $"100.64.1.{Peers.Count + 2}";
                Peers.Add(new MeshPeerDevice(pid, string.IsNullOrWhiteSpace(PairSession.SasPeerName) ? "New Device" : PairSession.SasPeerName, ip, "LAN P2P", 12, MeshDeviceLifecycleState.Connected, DeviceOwnership.Mine, false));
                RecordAudit("mesh.pair.approved", $"{pid} ({ip})");
            }
            else
            {
                PairSession = PairSession with { SasState = outcome is "rejected" or "timeout" or "incoming" ? outcome : "idle" };
            }
            Notify();
        }

        public FlxMeshSelfDeviceState OpenSubnetEditFromHelp()
        {
            SelfDevice = SelfDevice with { SubnetSharingEnabled = true };
            EditingDeviceId = "self";
            RecordAudit("mesh.subnet.enable_prompt", string.Join(",", SelfDevice.SubnetRoutes));
            Notify();
            return SelfDevice;
        }

        public bool DeletePeer(string peerId, bool confirmed)
        {
            if (!confirmed) return false;
            int removed = Peers.RemoveAll(p => p.PeerId == peerId);
            if (removed > 0)
            {
                RecordAudit("mesh.peer.delete", peerId);
                Notify();
                return true;
            }
            return false;
        }

        public void SetRoutingMode(string mode)
        {
            RoutingMode = FlxRoutingModes.NormalizeForegroundMode(mode);
            RecordAudit("mode.set", RoutingMode);
            Notify();
        }

        public void SetNodeStrategy(string strategy)
        {
            NodeStrategy = FlxNodeStrategies.Normalize(strategy);
            RecordAudit("strategy.set", NodeStrategy);
            Notify();
        }

        public void SetTakeoverMode(string mode)
        {
            TakeoverMode = mode == "tun" ? "tun" : "sysproxy";
            RecordAudit("takeover.set", TakeoverMode);
            Notify();
        }

        public void FallbackToSysProxy()
        {
            TakeoverMode = "sysproxy";
            RecordAudit("takeover.fallback", "sysproxy");
            ShowToast(T("已切换为系统代理", "Switched to System Proxy"));
        }

        public void AuthorizeWintun()
        {
            WintunPermissionGranted = true;
            TakeoverMode = "tun";
            RecordAudit("tun.authorize", "wintun.dll");
            ShowToast(T("已授权虚拟网卡", "Virtual NIC authorized"));
        }

        public FlxRuleGroupRecord ActiveRuleGroup() =>
            RuleGroups.FirstOrDefault(g => g.GroupId == ActiveRuleGroupId) ?? RuleGroups[0];

        public FlxRuleGroupRecord CreateRuleGroup(string name, string? duplicateFromId = null)
        {
            string gid = $"rg-{RuleGroups.Count + 1}";
            var src = duplicateFromId == null ? null : RuleGroups.FirstOrDefault(g => g.GroupId == duplicateFromId);
            var copied = src == null ? Array.Empty<FlxRuleEntryRecord>() : src.Rules.ToArray();
            var grp = new FlxRuleGroupRecord(gid, string.IsNullOrWhiteSpace(name) ? $"Group {RuleGroups.Count + 1}" : name.Trim(), "custom", copied);
            RuleGroups.Add(grp);
            ActiveRuleGroupId = gid;
            RecordAudit("rules.group.create", grp.Name);
            Notify();
            return grp;
        }

        public async Task SelectLocalePreferenceAsync(string code, CancellationToken ct = default)
        {
            LocalePreference = FlxDynamicI18n.NormalizeStandardCode(code);
            ActiveLocale = FlxDynamicI18n.NormalizeConcreteCode(LocalePreference);
            Notify();
            if (!FlxDynamicI18n.IsBuiltin(ActiveLocale))
            {
                await FlxDynamicI18n.FetchPackAsync(ActiveLocale, ct).ConfigureAwait(false);
            }
            Notify();
        }
    }
}
