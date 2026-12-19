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
@MainActor @inline(never)
func QrCameraCaptureView(
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onDetected: @escaping (String) -> Void,
    onCancel: @escaping () -> Void
) -> AnyView {
    func enc(_ auth: AVAuthorizationStatus, _ hasCam: Bool, _ failed: Bool) -> Int {
        (auth.rawValue & 7) | (hasCam ? 8 : 0) | (failed ? 16 : 0)
    }
    func fallbackNotice(icon: String, message: String) -> AnyView {
        flxVC2(10, palette.ic(icon, _fs(44, 4, 22)), palette.t(message, _fs(24, 0, 22)).flxTextAlign(.center).flxWrap())
            .flxFlexFrame(maxWidth: .infinity, minHeight: 140).flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 10)
    }
    let initVal = enc(AVCaptureDevice.authorizationStatus(for: .video), QrCameraAvailability.hasVideoCaptureDevice, false)
    return _flxIntState(initVal) { st in
        let v = st.wrappedValue
        let authState = AVAuthorizationStatus(rawValue: v & 7) ?? .notDetermined
        let hasCamera = (v & 8) != 0
        let captureFailed = (v & 16) != 0
        var rows: [AnyView] = [
            flxSp2(8, palette.u(localeStore, _Uk.add_qr_camera_title, _fs(29, 2, 21)), _flxPlainBtn(palette.ic("xmark", _fs(22, 2, 22)).flxFrame(width: 24, height: 24), action: onCancel))
        ]
        if !hasCamera || captureFailed {
            rows.append(fallbackNotice(icon: "video.slash", message: localeStore.ui(_Uk.add_qr_camera_unavailable)))
        } else if authState == .denied || authState == .restricted {
            rows.append(flxVC2(10, fallbackNotice(icon: "lock.shield", message: localeStore.ui(_Uk.add_qr_camera_denied)), palette.ub(localeStore, _Uk.perm_open_settings, "gearshape") {
                if let url = FlxPermissionDeepLink.validatedURL(FlxPermissionKind.camera.primarySettingsDeepLink) { NSWorkspace.shared.open(url) }
            }))
        } else if authState == .authorized {
            rows.append(flxZList([
                CameraPreviewRepresentable(onDetected: onDetected, onCaptureError: { _flxSetBit(st, 16, true) }).flxFrame(height: 240).clipShape(flxRR(10)).flxAny(),
                flxRR(10).strokeBorder(palette.cardBorder, lineWidth: 0.75).flxFrame(height: 240),
                flxRR(12).strokeBorder(palette.accent.opacity(0.85), lineWidth: 1.5).flxFrame(width: 156, height: 156)
            ]))
            rows.append(palette.u(localeStore, _Uk.add_qr_camera_hint, _fs(24, 0, 22)))
        } else {
            rows.append(FlxPermissionsUI.explanationBlock(kind: .camera, palette: palette, localeStore: localeStore))
        }
        var foot: [AnyView] = [
            flxSpacer(),
            AnyView(palette.ub(localeStore, authState == .notDetermined ? _Uk.perm_preprompt_later : _Uk.add_qr_close, nil, _bf(30, 14, 24, false, false), onCancel).keyboardShortcut(.cancelAction))
        ]
        if hasCamera && !captureFailed && authState == .notDetermined {
            foot.append(palette.upb(localeStore, _Uk.perm_preprompt_confirm, nil, _bf(30, 14, 24, false, false)) {
                AVCaptureDevice.requestAccess(for: .video) { granted in
                    DispatchQueue.main.async { st.wrappedValue = (st.wrappedValue & ~7) | ((granted ? AVAuthorizationStatus.authorized : .denied).rawValue & 7) }
                }
            })
        }
        rows.append(flxHL(8, foot))
        return flxVL(14, rows)
            .flxPad(18).flxFrame(width: 380).flxFillBg(palette.stage)
            .flxOnAppear {
                st.wrappedValue = enc(AVCaptureDevice.authorizationStatus(for: .video), QrCameraAvailability.hasVideoCaptureDevice, false)
            }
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
