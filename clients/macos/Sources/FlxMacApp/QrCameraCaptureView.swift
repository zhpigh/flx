// SPDX-License-Identifier: Apache-2.0

import AppKit
import AVFoundation
import FlxClientCore
import SwiftUI
import Vision

/// Native macOS camera availability & permission helper (0 third-party dependencies).
enum QrCameraAvailability {
    static var videoDevices: [AVCaptureDevice] {
        AVCaptureDevice.DiscoverySession(
            deviceTypes: [.builtInWideAngleCamera, .external],
            mediaType: .video,
            position: .unspecified
        ).devices
    }
    static var hasVideoCaptureDevice: Bool {
        !videoDevices.isEmpty || AVCaptureDevice.default(for: .video) != nil
    }
}

/// Native macOS QR scanner sheet (`MAC-10`):
/// - `[摄像头扫码 | 框选屏幕二维码]` 2-tab segmented control
/// - `切换镜头` camera selector pill when >= 2 cameras exist
/// - `选择图片` footer button (`NSOpenPanel` + `QrCodeDecoder.decode`)
/// - Real screen-region QR decode via `screencapture -i -x` + `QrCodeDecoder.decode`
@MainActor @inline(never)
func QrCameraCaptureView(
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onDetected: @escaping (String) -> Void,
    onCancel: @escaping () -> Void
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    func enc(_ auth: AVAuthorizationStatus, _ hasCam: Bool, _ failed: Bool) -> Int {
        (auth.rawValue & 7) | (hasCam ? 8 : 0) | (failed ? 16 : 0)
    }
    func fallbackNotice(icon: String, message: String) -> AnyView {
        flxVC2(10, palette.ic(icon, _fs(44, 4, 22)), palette.t(message, _fs(24, 0, 22)).flxTextAlign(.center).flxWrap())
            .flxFlexFrame(maxWidth: .infinity, minHeight: 140).flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 10)
    }
    let initVal = enc(AVCaptureDevice.authorizationStatus(for: .video), QrCameraAvailability.hasVideoCaptureDevice, false)
    // bag.i = (camStateBits) | (tab << 8) | (cameraIdx << 12); bag.s0 = statusError
    return _flxBagState(_FlxBag(i: initVal, s0: "")) { bag in
        let raw = bag.wrappedValue.i
        let authState = AVAuthorizationStatus(rawValue: raw & 7) ?? .notDetermined
        let hasCamera = (raw & 8) != 0
        let captureFailed = (raw & 16) != 0
        let tab = (raw >> 8) & 1 // 0 = 摄像头扫码, 1 = 框选屏幕二维码
        let camIdx = (raw >> 12) & 0xF
        let devices = QrCameraAvailability.videoDevices
        let activeCamId = devices.isEmpty ? nil : devices[camIdx % devices.count].uniqueID

        let setTab: (Int) -> Void = { next in
            bag.wrappedValue.i = (bag.wrappedValue.i & ~(1 << 8)) | ((next & 1) << 8)
            bag.wrappedValue.s0 = ""
        }

        let chooseImage: () -> Void = {
            let panel = NSOpenPanel()
            panel.canChooseFiles = true; panel.canChooseDirectories = false; panel.allowsMultipleSelection = false
            panel.allowedContentTypes = [.png, .jpeg, .heic, .webP, .tiff, .image]
            guard panel.runModal() == .OK, let url = panel.url else { return }
            Task.detached(priority: .userInitiated) {
                let decoded = try? QrCodeDecoder.decode(fileURL: url)
                await MainActor.run {
                    if let payload = decoded, !payload.isEmpty { onDetected(payload) }
                    else { bag.wrappedValue.s0 = localeStore.ui(_Uk.add_qr_not_found) }
                }
            }
        }

        let captureScreenRegion: () -> Void = {
            bag.wrappedValue.s0 = ""
            let tmpPath = NSTemporaryDirectory() + "flx-qr-screen-\(UUID().uuidString).png"
            Task.detached(priority: .userInitiated) {
                let proc = Process()
                proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
                proc.arguments = ["-i", "-x", tmpPath]
                try? proc.run()
                proc.waitUntilExit()
                let url = URL(fileURLWithPath: tmpPath)
                defer { try? FileManager.default.removeItem(at: url) }
                let decoded = FileManager.default.fileExists(atPath: tmpPath) ? (try? QrCodeDecoder.decode(fileURL: url)) : nil
                await MainActor.run {
                    if let payload = decoded, !payload.isEmpty { onDetected(payload) }
                    else if proc.terminationStatus == 0 { bag.wrappedValue.s0 = localeStore.ui(_Uk.add_qr_not_found) }
                }
            }
        }

        var rows: [AnyView] = [
            flxSp2(8, palette.u(localeStore, _Uk.add_qr_camera_title, _fs(29, 2, 21)), _flxPlainBtn(palette.ic("xmark", _fs(22, 2, 22)).flxFrame(width: 24, height: 24), action: onCancel)),
            flxSegmented(labels: [L("摄像头扫码"), L("框选屏幕二维码")], selected: tab, palette: palette, compact: true, equalWidth: true, onSelect: setTab)
        ]

        if tab == 1 {
            rows.append(
                flxVC3(10,
                    palette.ic("viewfinder.rectangular", _fs(44, 4, 22)),
                    palette.t(L("拖动框选屏幕上任意区域的二维码，松开后自动识别"), _fs(24, 0, 22)).flxTextAlign(.center).flxWrap(),
                    palette.pb(L("开始框选屏幕"), "crop", _bf(30, 14, 24, false, false), captureScreenRegion)
                )
                .flxFlexFrame(maxWidth: .infinity, minHeight: 188).flxPad(18).craftElevatedCard(palette: palette, cornerRadius: 10)
            )
        } else if !hasCamera || captureFailed {
            rows.append(fallbackNotice(icon: "video.slash", message: localeStore.ui(_Uk.add_qr_camera_unavailable)))
        } else if authState == .denied || authState == .restricted {
            rows.append(flxVC2(10, fallbackNotice(icon: "lock.shield", message: localeStore.ui(_Uk.add_qr_camera_denied)), palette.ub(localeStore, _Uk.perm_open_settings, "gearshape") {
                if let url = FlxPermissionDeepLink.validatedURL(FlxPermissionKind.camera.primarySettingsDeepLink) { NSWorkspace.shared.open(url) }
            }))
        } else if authState == .authorized {
            var overlayItems: [AnyView] = [
                CameraPreviewRepresentable(deviceId: activeCamId, onDetected: onDetected, onCaptureError: { bag.wrappedValue.i |= 16 })
                    .flxFrame(height: 228).craftBoxSurface(fill: .clear, border: palette.cardBorder, radius: 10, lineWidth: 0.5),
                flxRR(12).strokeBorder(palette.accent.opacity(0.85), lineWidth: 1.4).flxFrame(width: 152, height: 152)
            ]
            if devices.count > 1 {
                overlayItems.append(
                    palette.b(L("切换镜头"), "arrow.triangle.2.circlepath.camera", _bf(24, 9, 21, false, false)) {
                        let nextIdx = (camIdx + 1) % devices.count
                        bag.wrappedValue.i = (bag.wrappedValue.i & ~(0xF << 12)) | ((nextIdx & 0xF) << 12)
                    }.flxPad(8).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                )
            }
            rows.append(flxZList(overlayItems))
            rows.append(palette.u(localeStore, _Uk.add_qr_camera_hint, _fs(24, 0, 22)))
        } else {
            rows.append(FlxPermissionsUI.explanationBlock(kind: .camera, palette: palette, localeStore: localeStore))
        }

        if !bag.wrappedValue.s0.isEmpty {
            rows.append(palette.t(bag.wrappedValue.s0, _fs(22, 1, 30)))
        }

        var foot: [AnyView] = [
            palette.b(L("选择图片"), "photo", _bf(30, 12, 23, false, false), chooseImage),
            flxSpacer(),
            AnyView(palette.ub(localeStore, (tab == 0 && authState == .notDetermined) ? _Uk.perm_preprompt_later : _Uk.add_qr_close, nil, _bf(30, 14, 24, false, false), onCancel).keyboardShortcut(.cancelAction))
        ]
        if tab == 0 && hasCamera && !captureFailed && authState == .notDetermined {
            foot.append(palette.upb(localeStore, _Uk.perm_preprompt_confirm, nil, _bf(30, 14, 24, false, false)) {
                AVCaptureDevice.requestAccess(for: .video) { granted in
                    DispatchQueue.main.async {
                        bag.wrappedValue.i = (bag.wrappedValue.i & ~7) | ((granted ? AVAuthorizationStatus.authorized : .denied).rawValue & 7)
                    }
                }
            })
        }
        rows.append(flxHL(8, foot))
        return flxVL(13, rows)
            .flxPad(18).flxFrame(width: 400).flxFillBg(palette.stage)
            .flxOnAppear {
                let fresh = enc(AVCaptureDevice.authorizationStatus(for: .video), QrCameraAvailability.hasVideoCaptureDevice, false)
                bag.wrappedValue.i = (bag.wrappedValue.i & ~31) | fresh
            }
    }
}

private struct CameraPreviewRepresentable: NSViewRepresentable {
    let deviceId: String?
    let onDetected: (String) -> Void
    let onCaptureError: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(deviceId: deviceId, onDetected: onDetected, onCaptureError: onCaptureError)
    }

    func makeNSView(context: Context) -> CameraPreviewNSView {
        let view = CameraPreviewNSView()
        context.coordinator.startSession(in: view)
        return view
    }

    func updateNSView(_ nsView: CameraPreviewNSView, context: Context) {
        context.coordinator.updateCallbacks(deviceId: deviceId, in: nsView, onDetected: onDetected, onCaptureError: onCaptureError)
    }

    static func dismantleNSView(_ nsView: CameraPreviewNSView, coordinator: Coordinator) {
        nsView.detach()
        coordinator.stopSession()
    }

    final class Coordinator: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
        private let stateLock = NSLock()
        private var currentDeviceId: String?
        private var onDetectedBox: (String) -> Void
        private var onCaptureErrorBox: () -> Void
        private var isStopped: Bool = false
        private var didDeliver: Bool = false

        private let session = AVCaptureSession()
        private let videoQueue = DispatchQueue(label: "dev.flx.macos.qr-camera")
        private var videoOutput: AVCaptureVideoDataOutput?
        private weak var previewView: CameraPreviewNSView?
        private var lastScanTime: CFAbsoluteTime = 0

        init(deviceId: String?, onDetected: @escaping (String) -> Void, onCaptureError: @escaping () -> Void) {
            self.currentDeviceId = deviceId
            self.onDetectedBox = onDetected
            self.onCaptureErrorBox = onCaptureError
        }

        deinit {
            stopSession()
        }

        func updateCallbacks(deviceId: String?, in view: CameraPreviewNSView, onDetected: @escaping (String) -> Void, onCaptureError: @escaping () -> Void) {
            stateLock.lock()
            let switched = deviceId != currentDeviceId
            currentDeviceId = deviceId
            onDetectedBox = onDetected
            onCaptureErrorBox = onCaptureError
            stateLock.unlock()
            if switched {
                stopSession()
                startSession(in: view)
            }
        }

        func startSession(in view: CameraPreviewNSView) {
            previewView = view
            stateLock.lock()
            isStopped = false
            didDeliver = false
            let devId = currentDeviceId
            stateLock.unlock()

            let device = devId.flatMap { AVCaptureDevice(uniqueID: $0) } ?? AVCaptureDevice.default(for: .video)
            guard let device,
                  let input = try? AVCaptureDeviceInput(device: device) else {
                notifyCaptureError()
                return
            }

            let output = AVCaptureVideoDataOutput()
            output.alwaysDiscardsLateVideoFrames = true
            output.setSampleBufferDelegate(self, queue: videoQueue)

            session.beginConfiguration()
            session.sessionPreset = .medium
            if session.canAddInput(input) {
                session.addInput(input)
            } else {
                session.commitConfiguration()
                notifyCaptureError()
                return
            }
            if session.canAddOutput(output) {
                session.addOutput(output)
                videoOutput = output
            }
            session.commitConfiguration()
            view.attach(session: session)

            videoQueue.async { [weak self, session] in
                guard let self else { return }
                self.stateLock.lock()
                let cancelled = self.isStopped
                self.stateLock.unlock()
                if !cancelled && !session.isRunning {
                    session.startRunning()
                }
            }
        }

        func stopSession() {
            stateLock.lock()
            if isStopped {
                stateLock.unlock()
                return
            }
            isStopped = true
            stateLock.unlock()

            let view = previewView
            DispatchQueue.main.async {
                view?.detach()
            }

            let currentOutput = videoOutput
            videoOutput = nil
            let captureSession = session
            videoQueue.async {
                currentOutput?.setSampleBufferDelegate(nil, queue: nil)
                if captureSession.isRunning {
                    captureSession.stopRunning()
                }
                captureSession.beginConfiguration()
                for input in captureSession.inputs {
                    captureSession.removeInput(input)
                }
                for output in captureSession.outputs {
                    captureSession.removeOutput(output)
                }
                captureSession.commitConfiguration()
            }
        }

        private func notifyCaptureError() {
            stateLock.lock()
            let errCallback = onCaptureErrorBox
            stateLock.unlock()
            DispatchQueue.main.async {
                errCallback()
            }
        }

        func captureOutput(
            _ output: AVCaptureOutput,
            didOutput sampleBuffer: CMSampleBuffer,
            from connection: AVCaptureConnection
        ) {
            stateLock.lock()
            let skip = isStopped || didDeliver
            stateLock.unlock()
            guard !skip else { return }

            let now = CFAbsoluteTimeGetCurrent()
            guard now - lastScanTime >= 0.2 else { return }
            lastScanTime = now

            autoreleasepool {
                guard let pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
                let request = VNDetectBarcodesRequest()
                request.symbologies = [.qr]
                let handler = VNImageRequestHandler(cvPixelBuffer: pixelBuffer, options: [:])
                guard (try? handler.perform([request])) != nil,
                      let results = request.results else {
                    return
                }
                for item in results {
                    if let payload = item.payloadStringValue?
                        .trimmingCharacters(in: .whitespacesAndNewlines),
                       !payload.isEmpty {
                        stateLock.lock()
                        if isStopped || didDeliver {
                            stateLock.unlock()
                            return
                        }
                        didDeliver = true
                        let callback = onDetectedBox
                        stateLock.unlock()

                        stopSession()
                        DispatchQueue.main.async {
                            callback(payload)
                        }
                        break
                    }
                }
            }
        }
    }
}

private final class CameraPreviewNSView: NSView {
    private var previewLayer: AVCaptureVideoPreviewLayer?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    required init?(coder: NSCoder) {
        nil
    }

    func attach(session: AVCaptureSession) {
        detach()
        let layer = AVCaptureVideoPreviewLayer(session: session)
        layer.videoGravity = .resizeAspectFill
        layer.frame = bounds
        self.layer?.addSublayer(layer)
        self.previewLayer = layer
    }

    func detach() {
        previewLayer?.session = nil
        previewLayer?.removeFromSuperlayer()
        previewLayer = nil
    }

    override func layout() {
        super.layout()
        previewLayer?.frame = bounds
    }
}
