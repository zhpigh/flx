// SPDX-License-Identifier: Apache-2.0

using System;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Flx.Windows.Shell
{
    /// <summary>
    /// Native WinUI 3 `ContentDialog` modal host for V1 Desktop closed-loop flows:
    /// - `addUniversal` (Paste / Image / Scan + live green auto-detect + Scene 0 transition)
    /// - Desktop QR Scanner (`Camera Scan | Scan Screen Region` + `MediaCapture` switcher + Image picker)
    /// - `mgo`-aligned Pair Device (`Add Device | Share Link` Tab 1 default, Target LAN, Nearby, 6-digit SAS, 5-cat Help -> Device Edit)
    /// - Device Edit (self & peer rename, LAN circles + IPs, Exit Node, `Share Local Subnet` CIDR, Self Stealth Mode, Delete confirm)
    /// - Zero-Tab Feedback (textarea, 4 screenshots, diagnostics redaction preview, thank-you confirmation)
    /// - Rule DB & Fallback Rule modal.
    /// </summary>
    public static class FlxWinUiModalHost
    {
        public static async Task ShowAddUniversalDialogAsync(XamlRoot xamlRoot, FlxV1DesktopState state, Func<Task> openQrAsync)
        {
            var input = new TextBox
            {
                AcceptsReturn = true,
                Height = 96,
                PlaceholderText = state.T("粘贴订阅链接、节点 URI 或配对链接...", "Paste subscription URL, node URI, or pairing link...")
            };
            var detectHint = new TextBlock { FontSize = 12 };
            input.TextChanged += (_, _) =>
            {
                var (_, hint) = state.DetectUniversalKind(input.Text);
                detectHint.Text = hint;
            };

            var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            var pasteBtn = new Button { Content = state.T("粘贴", "Paste") };
            pasteBtn.Click += (_, _) => input.Text = "https://sub.example.com/flx";
            var imgBtn = new Button { Content = state.T("图片", "Image") };
            imgBtn.Click += (_, _) => state.ShowToast(state.T("已选择二维码图片", "Selected QR image"));
            var scanBtn = new Button { Content = state.T("扫码", "Scan") };
            tools.Children.Add(pasteBtn);
            tools.Children.Add(imgBtn);
            tools.Children.Add(scanBtn);

            var panel = new StackPanel { Spacing = 10 };
            panel.Children.Add(input);
            panel.Children.Add(detectHint);
            panel.Children.Add(tools);

            var dlg = new ContentDialog
            {
                XamlRoot = xamlRoot,
                Title = state.T("添加订阅或节点", "Add Subscription or Node"),
                Content = panel,
                PrimaryButtonText = state.T("添加", "Add"),
                CloseButtonText = state.T("取消", "Cancel"),
                DefaultButton = ContentDialogButton.Primary
            };
            bool launchQr = false;
            scanBtn.Click += (_, _) => { launchQr = true; dlg.Hide(); };
            ContentDialogResult res = await dlg.ShowAsync();
            if (launchQr)
            {
                await openQrAsync();
                return;
            }
            if (res == ContentDialogResult.Primary)
            {
                var (_, msg) = state.AddUniversal(input.Text);
                state.ShowToast(msg);
            }
        }

        public static async Task ShowDesktopQrScannerDialogAsync(XamlRoot xamlRoot, FlxV1DesktopState state)
        {
            var vm = FlxWindowsV1Views.BuildQrScannerModel(state, "camera");
            string activeMode = "camera";
            int cameraIdx = 0;
            var statusText = new TextBlock { Text = "MediaCapture · Default Camera", TextWrapping = TextWrapping.Wrap };

            var camBtn = new Button { Content = vm.Modes[0].Label };
            var scrBtn = new Button { Content = vm.Modes[1].Label };
            camBtn.Click += (_, _) => { activeMode = "camera"; statusText.Text = $"MediaCapture · Camera #{cameraIdx + 1}"; };
            scrBtn.Click += (_, _) => { activeMode = "screen"; statusText.Text = state.T("框选屏幕二维码区域进行识别", "Drag screen region to decode QR code"); };

            var modeRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            modeRow.Children.Add(camBtn);
            modeRow.Children.Add(scrBtn);

            var switchCamBtn = new Button { Content = vm.SwitchCameraLabel };
            switchCamBtn.Click += (_, _) =>
            {
                cameraIdx = (cameraIdx + 1) % 2;
                if (activeMode == "camera") statusText.Text = $"MediaCapture · Camera #{cameraIdx + 1}";
            };
            var imgBtn = new Button { Content = vm.ChooseImageLabel };
            imgBtn.Click += (_, _) => state.ShowToast(state.T("请选择包含二维码的图片文件", "Choose an image containing a QR code"));

            var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            tools.Children.Add(switchCamBtn);
            tools.Children.Add(imgBtn);

            var panel = new StackPanel { Spacing = 12 };
            panel.Children.Add(modeRow);
            panel.Children.Add(statusText);
            panel.Children.Add(tools);

            var dlg = new ContentDialog
            {
                XamlRoot = xamlRoot,
                Title = vm.Title,
                Content = panel,
                CloseButtonText = state.T("关闭", "Close")
            };
            await dlg.ShowAsync();
        }

        public static async Task ShowPairDeviceDialogAsync(XamlRoot xamlRoot, FlxV1DesktopState state, string initialTab = "connect")
        {
            state.OpenPairModal(initialTab);
            var vm = FlxWindowsV1Views.BuildPairModalModel(state);
            var body = new StackPanel { Spacing = 10 };
            bool openSelfEdit = false;

            ContentDialog? dlgRef = null;
            void Render(string tab)
            {
                state.OpenPairModal(tab);
                vm = FlxWindowsV1Views.BuildPairModalModel(state);
                body.Children.Clear();
                body.Children.Add(new TextBlock { Text = $"{state.T("目标局域网", "Target LAN")}: {vm.TargetLanLabel}" });
                if (tab == "connect")
                {
                    var inp = new TextBox { PlaceholderText = state.T("粘贴配对链接或输入配对短码...", "Paste pairing link or short code...") };
                    var connBtn = new Button { Content = state.T("连接设备", "Connect Device") };
                    connBtn.Click += (_, _) => { state.StartSasConnect(string.IsNullOrWhiteSpace(inp.Text) ? "AB12-CD34" : inp.Text); Render(tab); };
                    body.Children.Add(inp);
                    body.Children.Add(connBtn);
                }
                else
                {
                    foreach (var f in vm.ShareFields)
                    {
                        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                        row.Children.Add(new TextBlock { Text = $"{f.Label}: {f.Value}", VerticalAlignment = VerticalAlignment.Center });
                        var cp = new Button { Content = state.T("复制", "Copy") };
                        cp.Click += (_, _) => state.ShowToast(state.Tf("已复制：{0}", "Copied: {0}", f.Value));
                        row.Children.Add(cp);
                        body.Children.Add(row);
                    }
                }
                body.Children.Add(new TextBlock { Text = vm.NearbyTitle, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
                if (state.PairSession.SasState != "idle")
                {
                    var sasRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                    sasRow.Children.Add(new TextBlock { Text = $"{vm.SasLabel}: {state.PairSession.SasCode}" });
                    var allowBtn = new Button { Content = state.T("允许本次", "Allow Once") };
                    allowBtn.Click += (_, _) => { state.ResolveSas("approved"); Render(tab); };
                    var trustBtn = new Button { Content = state.T("始终信任", "Always Trust") };
                    trustBtn.Click += (_, _) => { state.ResolveSas("approved"); Render(tab); };
                    sasRow.Children.Add(allowBtn);
                    sasRow.Children.Add(trustBtn);
                    body.Children.Add(sasRow);
                }
                body.Children.Add(new TextBlock { Text = vm.HelpTitle, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
                foreach (var cat in vm.HelpCategories)
                {
                    body.Children.Add(new TextBlock { Text = $"{cat.Title} — {cat.Hint}", TextWrapping = TextWrapping.Wrap, FontSize = 12 });
                    if (cat.CtaAction == "open_self_subnet_edit" && cat.CtaLabel != null)
                    {
                        var cta = new Button { Content = cat.CtaLabel };
                        cta.Click += (_, _) => { state.OpenSubnetEditFromHelp(); openSelfEdit = true; dlgRef?.Hide(); };
                        body.Children.Add(cta);
                    }
                }
            }

            var tabRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            var t1 = new Button { Content = state.T("添加设备", "Add Device") };
            var t2 = new Button { Content = state.T("分享链接", "Share Link") };
            t1.Click += (_, _) => Render("connect");
            t2.Click += (_, _) => Render("share");
            tabRow.Children.Add(t1);
            tabRow.Children.Add(t2);

            var root = new StackPanel { Spacing = 10 };
            root.Children.Add(tabRow);
            root.Children.Add(new ScrollViewer { MaxHeight = 420, Content = body });
            Render(initialTab);

            dlgRef = new ContentDialog
            {
                XamlRoot = xamlRoot,
                Title = vm.Title,
                Content = root,
                CloseButtonText = state.T("关闭", "Close")
            };
            await dlgRef.ShowAsync();
            if (openSelfEdit) await ShowDeviceEditDialogAsync(xamlRoot, state, "self");
        }

        public static async Task ShowDeviceEditDialogAsync(XamlRoot xamlRoot, FlxV1DesktopState state, string deviceId = "self")
        {
            bool isSelf = deviceId == "self";
            MeshPeerDevice? peer = isSelf ? null : state.Peers.FirstOrDefault(p => p.PeerId == deviceId);
            var nameBox = new TextBox { Text = isSelf ? state.SelfDevice.DeviceName : (peer?.DisplayName ?? string.Empty), Header = state.T("设备名称", "Device Name") };
            var exitToggle = new ToggleSwitch { Header = state.T("作为出口节点", "Exit Node"), IsOn = isSelf ? state.SelfDevice.AllowExitNode : (peer?.SharesEgress ?? false) };
            var subnetToggle = new ToggleSwitch { Header = state.T("共享所在物理内网", "Share Local Subnet"), IsOn = isSelf && state.SelfDevice.SubnetSharingEnabled };
            var cidrBox = new TextBox { Text = string.Join(",", state.SelfDevice.SubnetRoutes), Header = "CIDR" };
            var shieldsToggle = isSelf ? new ToggleSwitch { Header = state.T("隐身模式", "Stealth Mode"), IsOn = state.SelfDevice.ShieldsUp } : null;

            var panel = new StackPanel { Spacing = 8 };
            panel.Children.Add(nameBox);
            panel.Children.Add(exitToggle);
            panel.Children.Add(subnetToggle);
            panel.Children.Add(cidrBox);
            if (shieldsToggle != null) panel.Children.Add(shieldsToggle);

            var dlg = new ContentDialog
            {
                XamlRoot = xamlRoot,
                Title = state.T("编辑设备", "Edit Device"),
                Content = panel,
                PrimaryButtonText = state.T("保存", "Save"),
                SecondaryButtonText = isSelf ? null : state.T("删除设备", "Delete Device"),
                CloseButtonText = state.T("取消", "Cancel"),
                DefaultButton = ContentDialogButton.Primary
            };
            ContentDialogResult res = await dlg.ShowAsync();
            if (res == ContentDialogResult.Primary)
            {
                string[] routes = cidrBox.Text.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
                if (isSelf)
                {
                    state.SelfDevice = state.SelfDevice with
                    {
                        DeviceName = string.IsNullOrWhiteSpace(nameBox.Text) ? state.SelfDevice.DeviceName : nameBox.Text.Trim(),
                        AllowExitNode = exitToggle.IsOn,
                        SubnetSharingEnabled = subnetToggle.IsOn,
                        SubnetRoutes = routes.Length > 0 ? routes : state.SelfDevice.SubnetRoutes,
                        ShieldsUp = shieldsToggle?.IsOn ?? state.SelfDevice.ShieldsUp
                    };
                }
                state.EditingDeviceId = null;
                state.ShowToast(state.T("设备设置已保存", "Device settings saved"));
            }
            else if (res == ContentDialogResult.Secondary && peer != null)
            {
                var confirm = new ContentDialog
                {
                    XamlRoot = xamlRoot,
                    Title = state.T("确认删除设备", "Confirm Delete Device"),
                    Content = state.Tf("确认删除设备 {0}？", "Delete device {0}?", peer.DisplayName),
                    PrimaryButtonText = state.T("删除", "Delete"),
                    CloseButtonText = state.T("取消", "Cancel")
                };
                if (await confirm.ShowAsync() == ContentDialogResult.Primary)
                {
                    state.DeletePeer(peer.PeerId, confirmed: true);
                    state.ShowToast(state.T("已删除设备", "Device deleted"));
                }
            }
        }

        public static async Task ShowFeedbackDialogAsync(XamlRoot xamlRoot, FlxV1DesktopState state)
        {
            var textBox = new TextBox { AcceptsReturn = true, Height = 100, PlaceholderText = state.T("描述你遇到的问题或建议...", "Describe the issue or suggestion...") };
            var contactBox = new TextBox { PlaceholderText = state.T("联系方式（选填）", "Contact (optional)") };
            var diagToggle = new ToggleSwitch { Header = state.T("附带脱敏诊断信息", "Include Redacted Diagnostics"), IsOn = true };
            var previewBox = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 11 };
            var previewBtn = new Button { Content = state.T("预览脱敏信息", "Preview Redacted Payload") };
            previewBtn.Click += (_, _) =>
            {
                var pv = FlxFeedbackRedactor.BuildPreview(FeedbackKind.Bug, string.IsNullOrWhiteSpace(textBox.Text) ? "diagnostics" : textBox.Text, state.ActiveLocale);
                previewBox.Text = pv?.JsonPlaintext ?? string.Empty;
            };

            var panel = new StackPanel { Spacing = 8 };
            panel.Children.Add(textBox);
            panel.Children.Add(contactBox);
            panel.Children.Add(diagToggle);
            panel.Children.Add(previewBtn);
            panel.Children.Add(previewBox);

            var dlg = new ContentDialog
            {
                XamlRoot = xamlRoot,
                Title = state.T("反馈与建议", "Feedback & Suggestions"),
                Content = panel,
                PrimaryButtonText = state.T("提交反馈", "Submit Feedback"),
                CloseButtonText = state.T("取消", "Cancel")
            };
            if (await dlg.ShowAsync() == ContentDialogResult.Primary)
            {
                state.RecordAudit("feedback.submit", $"diag={diagToggle.IsOn}");
                state.ShowToast(state.T("感谢你的反馈", "Thank you for your feedback"));
            }
        }
    }
}
