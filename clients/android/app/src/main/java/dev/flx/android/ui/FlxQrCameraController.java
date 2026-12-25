// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.ui;

import android.content.Context;
import android.graphics.ImageFormat;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Size;
import android.view.Surface;
import android.view.TextureView;
import dev.flx.android.qr.FlxQrDecoder;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Camera2 preview & YUV_420_888 luminance frame QR decoder controller for `FlxQrScannerActivity`.
 */
final class FlxQrCameraController {
    interface OnDecodedListener {
        void onQrDecoded(String payload);
    }

    private final Context ctx;
    private final TextureView previewView;
    private final OnDecodedListener listener;
    private CameraDevice cameraDevice;
    private CameraCaptureSession captureSession;
    private CaptureRequest.Builder previewRequestBuilder;
    private ImageReader imageReader;
    private HandlerThread bgThread;
    private Handler bgHandler;
    private String cameraId;
    private boolean hasFlash = false;
    private boolean torchOn = false;
    private final AtomicBoolean decoded = new AtomicBoolean(false);
    private final AtomicBoolean analyzing = new AtomicBoolean(false);
    private long lastAttemptMs = 0L;

    FlxQrCameraController(Context ctx, TextureView previewView, OnDecodedListener listener) {
        this.ctx = ctx;
        this.previewView = previewView;
        this.listener = listener;
    }

    void startThread() {
        if (bgThread != null) return;
        bgThread = new HandlerThread("flx-qr-cam");
        bgThread.start();
        bgHandler = new Handler(bgThread.getLooper());
    }

    void stopThread() {
        if (bgThread == null) return;
        bgThread.quitSafely();
        try { bgThread.join(500); } catch (InterruptedException ignored) { }
        bgThread = null;
        bgHandler = null;
    }

    void openCamera() {
        if (cameraDevice != null) return;
        startThread();
        try {
            CameraManager mgr = (CameraManager) ctx.getSystemService(Context.CAMERA_SERVICE);
            if (mgr == null) return;
            Size bestSize = new Size(640, 480);
            for (String id : mgr.getCameraIdList()) {
                CameraCharacteristics cc = mgr.getCameraCharacteristics(id);
                Integer facing = cc.get(CameraCharacteristics.LENS_FACING);
                if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) {
                    cameraId = id;
                    Boolean flash = cc.get(CameraCharacteristics.FLASH_INFO_AVAILABLE);
                    hasFlash = flash != null && flash;
                    StreamConfigurationMap map = cc.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
                    if (map != null) bestSize = pickAnalysisSize(map.getOutputSizes(ImageFormat.YUV_420_888));
                    break;
                }
            }
            if (cameraId == null && mgr.getCameraIdList().length > 0) cameraId = mgr.getCameraIdList()[0];
            if (cameraId == null) return;

            imageReader = ImageReader.newInstance(bestSize.getWidth(), bestSize.getHeight(), ImageFormat.YUV_420_888, 2);
            imageReader.setOnImageAvailableListener(this::onCameraFrame, bgHandler);
            mgr.openCamera(cameraId, stateCallback, bgHandler);
        } catch (Throwable ignored) { }
    }

    void closeCamera() {
        try { if (captureSession != null) { captureSession.close(); captureSession = null; } } catch (Throwable ignored) { }
        try { if (cameraDevice != null) { cameraDevice.close(); cameraDevice = null; } } catch (Throwable ignored) { }
        try { if (imageReader != null) { imageReader.close(); imageReader = null; } } catch (Throwable ignored) { }
    }

    boolean toggleTorch() {
        if (!hasFlash || captureSession == null || previewRequestBuilder == null) return torchOn;
        torchOn = !torchOn;
        try {
            previewRequestBuilder.set(CaptureRequest.FLASH_MODE,
                torchOn ? CaptureRequest.FLASH_MODE_TORCH : CaptureRequest.FLASH_MODE_OFF);
            captureSession.setRepeatingRequest(previewRequestBuilder.build(), null, bgHandler);
        } catch (Throwable ignored) { }
        return torchOn;
    }

    private static Size pickAnalysisSize(Size[] sizes) {
        if (sizes == null || sizes.length == 0) return new Size(640, 480);
        Size best = sizes[0];
        int bestDiff = Integer.MAX_VALUE;
        for (Size s : sizes) {
            if (s.getWidth() < 480 || s.getHeight() < 360) continue;
            int diff = Math.abs(s.getWidth() - 960) + Math.abs(s.getHeight() - 720);
            if (diff < bestDiff) { bestDiff = diff; best = s; }
        }
        return best;
    }

    private final CameraDevice.StateCallback stateCallback = new CameraDevice.StateCallback() {
        @Override public void onOpened(CameraDevice cd) { cameraDevice = cd; startPreviewSession(); }
        @Override public void onDisconnected(CameraDevice cd) { cd.close(); cameraDevice = null; }
        @Override public void onError(CameraDevice cd, int error) { cd.close(); cameraDevice = null; }
    };

    private void startPreviewSession() {
        try {
            SurfaceTexture st = previewView.getSurfaceTexture();
            if (st == null || cameraDevice == null || imageReader == null) return;
            st.setDefaultBufferSize(imageReader.getWidth(), imageReader.getHeight());
            Surface previewSurface = new Surface(st);
            Surface readerSurface = imageReader.getSurface();
            previewRequestBuilder = cameraDevice.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            previewRequestBuilder.addTarget(previewSurface);
            previewRequestBuilder.addTarget(readerSurface);
            previewRequestBuilder.set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
            cameraDevice.createCaptureSession(Arrays.asList(previewSurface, readerSurface),
                new CameraCaptureSession.StateCallback() {
                    @Override public void onConfigured(CameraCaptureSession session) {
                        captureSession = session;
                        try { session.setRepeatingRequest(previewRequestBuilder.build(), null, bgHandler); }
                        catch (Throwable ignored) { }
                    }
                    @Override public void onConfigureFailed(CameraCaptureSession session) { }
                }, bgHandler);
        } catch (Throwable ignored) { }
    }

    private void onCameraFrame(ImageReader reader) {
        Image img = null;
        try {
            img = reader.acquireLatestImage();
            if (img == null || decoded.get()) return;
            long now = System.currentTimeMillis();
            if (now - lastAttemptMs < 180 || !analyzing.compareAndSet(false, true)) return;
            lastAttemptMs = now;
            try {
                Image.Plane yPlane = img.getPlanes()[0];
                int w = img.getWidth();
                int h = img.getHeight();
                int rowStride = yPlane.getRowStride();
                ByteBuffer buf = yPlane.getBuffer();
                byte[] luma = new byte[w * h];
                if (rowStride == w) {
                    buf.get(luma, 0, w * h);
                } else {
                    for (int row = 0; row < h; row++) {
                        buf.position(row * rowStride);
                        buf.get(luma, row * w, w);
                    }
                }
                String hit = FlxQrDecoder.decodeLuminance(luma, w, h);
                if (hit != null && !hit.trim().isEmpty() && decoded.compareAndSet(false, true)) {
                    listener.onQrDecoded(hit.trim());
                }
            } finally {
                analyzing.set(false);
            }
        } catch (Throwable ignored) {
        } finally {
            if (img != null) img.close();
        }
    }
}
