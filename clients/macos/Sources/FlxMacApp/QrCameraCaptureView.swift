// SPDX-License-Identifier: Apache-2.0

import AppKit
import AVFoundation
import FlxClientCore
import SwiftUI
import Vision

/// Native macOS camera availability & permission helper (0 third-party dependencies).
enum QrCameraAvailability {
    static var hasVideoCaptureDevice: Bool {
        AVCaptureDevice.default(for: .video) != nil
    }
}

/// Native macOS `AVFoundation` + `Vision` live QR camera scanner sheet with graceful
/// permission-denied, no-camera, and input-init failure degradation.
struct QrCameraCaptureView: View {
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onDetected: (String) -> Void
    let onCancel: () -> Void

    @State private var authState: AVAuthorizationStatus = AVCaptureDevice.authorizationStatus(for: .video)
    @State private var hasCamera: Bool = QrCameraAvailability.hasVideoCaptureDevice
    @State private var captureFailed: Bool = false

    var body: AnyView {
        FlxVStack(alignment: .leading, spacing: 14) {
            FlxHStack {
                flxText(localeStore.ui("add.qr_camera_title"), 14.5, .semibold, palette.textPrimary)
                Spacer()
                FlxBtn(action: onCancel) {
                    flxIcon("xmark", 11, .semibold, palette.textSecondary)
                        .flxFrame(width: 24, height: 24)
                }
            }

            if !hasCamera || captureFailed {
                fallbackNotice(
                    icon: "video.slash",
                    message: localeStore.ui("add.qr_camera_unavailable")
                )
            } else if authState == .denied || authState == .restricted {
                FlxVStack(spacing: 10) {
                    fallbackNotice(icon: "lock.shield", message: localeStore.ui("add.qr_camera_denied"))
                    CraftBorderedButton(
                        title: localeStore.ui("perm.open_settings"),
                        systemImage: "gearshape",
                        height: 28,
                        horizontalPadding: 12,
                        palette: palette
                    ) {
                        if let url = FlxPermissionDeepLink.validatedURL(FlxPermissionKind.camera.primarySettingsDeepLink) {
                            NSWorkspace.shared.open(url)
                        }
                    }
                }
            } else if authState == .authorized {
                FlxZStack {
                    CameraPreviewRepresentable(
                        onDetected: onDetected,
                        onCaptureError: { captureFailed = true }
                    )
                    .flxFrame(height: 240)
                    .clipShape(flxRR(10))

                    flxRR(10)
                        .strokeBorder(palette.cardBorder, lineWidth: 0.75)
                        .flxFrame(height: 240)

                    flxRR(12)
                        .strokeBorder(palette.accent.opacity(0.85), lineWidth: 1.5)
                        .flxFrame(width: 156, height: 156)
                }

                flxText(localeStore.ui("add.qr_camera_hint"), 12, .regular, palette.textSecondary)
            } else {
                FlxPermissionsUI.explanationBlock(kind: .camera, palette: palette, localeStore: localeStore)
            }

            FlxHStack(spacing: 8) {
                Spacer()
                CraftBorderedButton(
                    title: localeStore.ui(authState == .notDetermined ? "perm.preprompt.later" : "add.qr_close"),
                    height: 30,
                    horizontalPadding: 14,
                    palette: palette,
                    action: onCancel
                )
                .keyboardShortcut(.cancelAction)
                if hasCamera && !captureFailed && authState == .notDetermined {
                    CraftPrimaryButton(
                        title: localeStore.ui("perm.preprompt.confirm"),
                        height: 30,
                        horizontalPadding: 14,
                        fontSize: 12,
                        palette: palette
                    ) {
                        AVCaptureDevice.requestAccess(for: .video) { granted in
                            DispatchQueue.main.async { authState = granted ? .authorized : .denied }
                        }
                    }
                }
            }
        }
        .flxPad(18)
        .flxFrame(width: 380)
        .flxFillBg(palette.stage)
        .flxOnAppear {
            captureFailed = false
            hasCamera = QrCameraAvailability.hasVideoCaptureDevice
            authState = AVCaptureDevice.authorizationStatus(for: .video)
        }
    }

    private func fallbackNotice(icon: String, message: String) -> AnyView {
        FlxVStack(spacing: 10) {
            flxIcon(icon, 22, .light, palette.textSecondary)
            flxText(message, 12, .regular, palette.textSecondary)
                .flxTextAlign(.center)
                .flxFixed(horizontal: false, vertical: true)
        }
        .flxFlexFrame(maxWidth: .infinity, minHeight: 140)
        .flxPad(16)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }
}

private struct CameraPreviewRepresentable: NSViewRepresentable {
    let onDetected: (String) -> Void
    let onCaptureError: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(onDetected: onDetected, onCaptureError: onCaptureError)
    }

    func makeNSView(context: Context) -> CameraPreviewNSView {
        let view = CameraPreviewNSView()
        context.coordinator.startSession(in: view)
        return view
    }

    func updateNSView(_ nsView: CameraPreviewNSView, context: Context) {
        context.coordinator.updateCallbacks(onDetected: onDetected, onCaptureError: onCaptureError)
    }

    static func dismantleNSView(_ nsView: CameraPreviewNSView, coordinator: Coordinator) {
        nsView.detach()
        coordinator.stopSession()
    }

    final class Coordinator: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
        private let stateLock = NSLock()
        private var onDetectedBox: (String) -> Void
        private var onCaptureErrorBox: () -> Void
        private var isStopped: Bool = false
        private var didDeliver: Bool = false

        private let session = AVCaptureSession()
        private let videoQueue = DispatchQueue(label: "dev.flx.macos.qr-camera")
        private var videoOutput: AVCaptureVideoDataOutput?
        private weak var previewView: CameraPreviewNSView?
        private var lastScanTime: CFAbsoluteTime = 0

        init(onDetected: @escaping (String) -> Void, onCaptureError: @escaping () -> Void) {
            self.onDetectedBox = onDetected
            self.onCaptureErrorBox = onCaptureError
        }

        deinit {
            stopSession()
        }

        func updateCallbacks(onDetected: @escaping (String) -> Void, onCaptureError: @escaping () -> Void) {
            stateLock.lock()
            onDetectedBox = onDetected
            onCaptureErrorBox = onCaptureError
            stateLock.unlock()
        }

        func startSession(in view: CameraPreviewNSView) {
            previewView = view
            stateLock.lock()
            isStopped = false
            didDeliver = false
            stateLock.unlock()

            guard let device = AVCaptureDevice.default(for: .video),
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
