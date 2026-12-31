package dev.rustliquidglass.host;

import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.opengl.GLSurfaceView;
import android.os.Bundle;
import android.text.TextPaint;
import android.text.TextUtils;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;

import java.nio.Buffer;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.function.IntConsumer;

import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

/** Glass overlay for an app-owned backdrop. Call the public methods on the UI thread. */
public final class LiquidGlassView extends GLSurfaceView {
    static {
        System.loadLibrary("rust_liquid_glass");
    }

    public static final class Tab {
        public final String label;
        public final Drawable icon;

        public Tab(String label, Drawable icon) {
            this.label = Objects.requireNonNull(label, "label");
            this.icon = Objects.requireNonNull(icon, "icon");
            if (label.trim().isEmpty()) throw new IllegalArgumentException("Empty tab label");
        }
    }

    private static final int TILE_WIDTH = 112;
    private static final int TILE_HEIGHT = 108;
    private final AccessibilityManager accessibilityManager;
    private final Object backdropLock = new Object();
    private final GlassRenderer glassRenderer = new GlassRenderer();
    private List<Tab> tabs = new ArrayList<>();
    private volatile int selected;
    private volatile Atlas atlas;
    private volatile Material material = new Material(0.32f, 8f);
    private volatile boolean immersiveLight = true;
    private volatile Viewport viewport;
    private IntConsumer selectionChanged = index -> {};
    private View backdropSource;
    private Bitmap capture;
    // A half-size source keeps software Canvas rasterization and texture uploads
    // small while the GPU still blurs this texture at half resolution again.
    private float backdropScale = 0.5f;
    private ByteBuffer backdropPixels;
    private int backdropWidth;
    private int backdropHeight;
    private long backdropRevision;
    private boolean capturePosted;
    private int activePointer = -1;
    private int accessibilityFocus = View.NO_ID;
    private int tabGeneration;
    private int selectionGeneration;

    public LiquidGlassView(Context context) {
        super(context);
        accessibilityManager = context.getSystemService(AccessibilityManager.class);
        setEGLContextClientVersion(3);
        setEGLConfigChooser(8, 8, 8, 8, 0, 0);
        // Composite the transparent GL surface over the Activity's own Views.
        setZOrderOnTop(true);
        getHolder().setFormat(PixelFormat.RGBA_8888);
        setPreserveEGLContextOnPause(true);
        setRenderer(glassRenderer);
        setRenderMode(RENDERMODE_WHEN_DIRTY);
        setFocusable(true);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
    }

    /** Supply 1–16 logical tabs, in reading order, with monochrome icon drawables. */
    public void setTabs(List<Tab> newTabs, int initialSelection) {
        Objects.requireNonNull(newTabs, "tabs");
        if (newTabs.isEmpty() || newTabs.size() > 16
                || initialSelection < 0 || initialSelection >= newTabs.size()) {
            throw new IllegalArgumentException("Expected 1–16 tabs and a valid selection");
        }
        List<Tab> copy = new ArrayList<>(newTabs);
        Atlas rendered = makeAtlas(copy);
        activePointer = -1;
        tabGeneration++;
        if (accessibilityFocus != View.NO_ID) {
            sendTabEvent(accessibilityFocus, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
            accessibilityFocus = View.NO_ID;
        }
        tabs = copy;
        selected = initialSelection;
        atlas = rendered;
        sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
        requestRender();
    }

    /** Change the visible selection without invoking the user selection listener. */
    public void setSelectedTab(int index) {
        if (index < 0 || index >= tabs.size()) throw new IllegalArgumentException("Invalid tab index");
        selectionGeneration++;
        selected = index;
        activePointer = -1;
        Atlas current = atlas;
        queueEvent(() -> glassRenderer.select(current, index));
        sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
        requestRender();
    }

    public int getSelectedTab() {
        return selected;
    }

    public void setOnSelectionChangedListener(IntConsumer listener) {
        selectionChanged = Objects.requireNonNull(listener, "listener");
    }

    /** Tint ranges from 0 to 1 and blur from 0 to 24 dp. Zero blur uses the raw backdrop. */
    public void setMaterial(float tint, float blurDp) {
        if (!(tint >= 0f && tint <= 1f && blurDp >= 0f && blurDp <= 24f)) {
            throw new IllegalArgumentException("Tint must be 0–1 and blur 0–24 dp");
        }
        material = new Material(tint, blurDp);
        requestRender();
    }

    /** Toggle the directional bevel and the highlight that follows the selection. */
    public void setImmersiveLightEnabled(boolean enabled) {
        immersiveLight = enabled;
        requestRender();
    }

    /**
     * Supply a separate, opaque View covering this overlay in the same window.
     * The View path uses software Canvas capture and must be drawable into a Bitmap.
     */
    public void setBackdropSource(View source) {
        Objects.requireNonNull(source, "source");
        if (source == this) throw new IllegalArgumentException("Backdrop contains the glass");
        for (android.view.ViewParent parent = getParent(); parent != null; parent = parent.getParent()) {
            if (parent == source) throw new IllegalArgumentException("Backdrop contains the glass");
        }
        backdropSource = source;
        invalidateBackdrop();
    }

    /**
     * Set the software-capture resolution from 0.25 to 1.0 of the overlay size.
     * Half size is the default and works well for blurred glass. Use full size
     * when crisp, unblurred background detail matters more than capture cost.
     */
    public void setBackdropScale(float scale) {
        if (!(scale >= 0.25f && scale <= 1f)) {
            throw new IllegalArgumentException("Backdrop scale must be 0.25–1");
        }
        if (backdropScale == scale) return;
        backdropScale = scale;
        if (capture != null) {
            capture.recycle();
            capture = null;
        }
        invalidateBackdrop();
    }

    /** Request a fresh source crop after scroll, layout, or content changes. */
    public void invalidateBackdrop() {
        if (backdropSource == null || capturePosted) return;
        capturePosted = true;
        postOnAnimation(captureTask);
    }

    private final Runnable captureTask = () -> {
        capturePosted = false;
        captureBackdrop();
    };

    private void captureBackdrop() {
        View source = backdropSource;
        int width = getWidth(), height = getHeight();
        if (source == null || !isAttachedToWindow() || !source.isLaidOut()
                || width < 1 || height < 1) return;
        int[] glassPosition = new int[2];
        int[] sourcePosition = new int[2];
        getLocationInWindow(glassPosition);
        source.getLocationInWindow(sourcePosition);
        int captureWidth = Math.max(1, Math.round(width * backdropScale));
        int captureHeight = Math.max(1, Math.round(height * backdropScale));
        if (capture == null || capture.getWidth() != captureWidth || capture.getHeight() != captureHeight) {
            if (capture != null) capture.recycle();
            capture = Bitmap.createBitmap(captureWidth, captureHeight, Bitmap.Config.ARGB_8888);
        }
        capture.eraseColor(0);
        Canvas canvas = new Canvas(capture);
        canvas.scale(backdropScale, backdropScale);
        canvas.translate(sourcePosition[0] - glassPosition[0] - source.getScrollX(),
                         sourcePosition[1] - glassPosition[1] - source.getScrollY());
        source.draw(canvas);
        capture.copyPixelsToBuffer(backdropBuffer(captureWidth, captureHeight));
        publishBackdrop(captureWidth, captureHeight);
    }

    /**
     * Submit an opaque, top-down RGBA8 viewport crop from your own capture path.
     * The buffer is read from its current position and its position is preserved.
     * Pass the same viewport as this overlay. Downsampled pixels are accepted.
     */
    public void submitBackdropRgba(int width, int height, ByteBuffer pixels) {
        Objects.requireNonNull(pixels, "pixels");
        int bytes = rgbaBytes(width, height);
        if (pixels.remaining() != bytes) throw new IllegalArgumentException("Expected packed RGBA8");
        backdropSource = null;
        backdropBuffer(width, height).put(pixels.duplicate());
        publishBackdrop(width, height);
    }

    private static int rgbaBytes(int width, int height) {
        if (width <= 0 || height <= 0) throw new IllegalArgumentException("Invalid backdrop size");
        return Math.multiplyExact(Math.multiplyExact(width, height), 4);
    }

    // UI writes staging storage. The GL thread only reads the published buffer.
    private ByteBuffer stagingPixels;
    private ByteBuffer backdropBuffer(int width, int height) {
        int bytes = rgbaBytes(width, height);
        if (stagingPixels == null || stagingPixels.capacity() != bytes) {
            stagingPixels = ByteBuffer.allocateDirect(bytes);
        }
        ((Buffer) stagingPixels).clear();
        return stagingPixels;
    }

    private void publishBackdrop(int width, int height) {
        synchronized (backdropLock) {
            ByteBuffer previous = backdropPixels;
            backdropPixels = stagingPixels;
            stagingPixels = previous;
            backdropWidth = width;
            backdropHeight = height;
            backdropRevision++;
        }
        requestRender();
    }

    private Atlas makeAtlas(List<Tab> source) {
        int width = TILE_WIDTH * source.size();
        Bitmap bitmap = Bitmap.createBitmap(width, TILE_HEIGHT, Bitmap.Config.ARGB_8888);
        try {
            Canvas canvas = new Canvas(bitmap);
            TextPaint text = new TextPaint(Paint.ANTI_ALIAS_FLAG);
            text.setColor(Color.WHITE);
            text.setTextSize(22f);
            text.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
            text.setTextAlign(Paint.Align.CENTER);
            float dp = getResources().getDisplayMetrics().density;
            float viewportDp = (getWidth() > 0 ? getWidth()
                    : getResources().getDisplayMetrics().widthPixels) / dp;
            float cellDp = (viewportDp - 80f) / source.size();
            float labelWidth = Math.max(18f, Math.min(TILE_WIDTH - 8f, 2f * cellDp - 8f));
            for (int i = 0; i < source.size(); i++) {
                Tab tab = source.get(i);
                int left = i * TILE_WIDTH;
                int center = left + TILE_WIDTH / 2;
                Rect oldBounds = new Rect(tab.icon.getBounds());
                try {
                    tab.icon.setBounds(center - 23, 12, center + 23, 58);
                    tab.icon.draw(canvas);
                } finally {
                    tab.icon.setBounds(oldBounds);
                }
                String label = TextUtils.ellipsize(tab.label, text, labelWidth,
                        TextUtils.TruncateAt.END).toString();
                canvas.drawText(label, center, 91f, text);
            }
            int[] colors = new int[width * TILE_HEIGHT];
            bitmap.getPixels(colors, 0, width, 0, 0, width, TILE_HEIGHT);
            ByteBuffer mask = ByteBuffer.allocateDirect(colors.length);
            for (int color : colors) mask.put((byte) (color >>> 24));
            return new Atlas(source.size(), mask);
        } finally {
            bitmap.recycle();
        }
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        super.onSizeChanged(width, height, oldWidth, oldHeight);
        if (width != oldWidth && !tabs.isEmpty()) setTabs(tabs, selected);
        updateViewport();
        invalidateBackdrop();
    }

    @Override
    protected void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        updateViewport();
        invalidateBackdrop();
    }

    @Override
    public void onRtlPropertiesChanged(int direction) {
        super.onRtlPropertiesChanged(direction);
        updateViewport();
    }

    private void updateViewport() {
        int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        viewport = new Viewport(getResources().getDisplayMetrics().density,
                getLayoutDirection() == LAYOUT_DIRECTION_RTL,
                night == Configuration.UI_MODE_NIGHT_YES);
        requestRender();
    }

    @Override
    public void onPause() {
        cancelGesture();
        super.onPause();
    }

    @Override
    public void onResume() {
        super.onResume();
        updateViewport();
        invalidateBackdrop();
    }

    @Override
    protected void onDetachedFromWindow() {
        removeCallbacks(captureTask);
        capturePosted = false;
        activePointer = -1;
        super.onDetachedFromWindow();
        // GLSurfaceView has stopped the GL thread and destroyed its EGL context.
        glassRenderer.dispose();
        if (capture != null) {
            capture.recycle();
            capture = null;
        }
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        updateViewport();
        invalidateBackdrop();
    }

    private float density() {
        return Math.max(0.05f, Math.min(getWidth() / 160f,
                Math.max(0.5f, getResources().getDisplayMetrics().density)));
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (tabs.isEmpty()) return false;
        int action = event.getActionMasked();
        int pointer = event.getActionIndex();
        if (action == MotionEvent.ACTION_DOWN) {
            float dp = density();
            if (event.getX() < 32f * dp || event.getX() > getWidth() - 32f * dp
                    || Math.abs(event.getY() - getHeight() / 2f) > 38f * dp) return false;
            activePointer = event.getPointerId(pointer);
        } else if (activePointer < 0) {
            return false;
        }
        switch (action) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_MOVE:
            case MotionEvent.ACTION_UP:
                int i = event.findPointerIndex(activePointer);
                if (i >= 0) sendTouch(action, activePointer, -1,
                        event.getX(i), event.getY(i), event.getEventTime());
                if (action == MotionEvent.ACTION_UP) {
                    activePointer = -1;
                    performClick();
                }
                break;
            case MotionEvent.ACTION_POINTER_UP:
                if (event.getPointerId(pointer) == activePointer) {
                    int next = pointer == 0 ? 1 : 0;
                    int nextId = event.getPointerId(next);
                    sendTouch(action, activePointer, nextId,
                            event.getX(next), event.getY(next), event.getEventTime());
                    activePointer = nextId;
                }
                break;
            case MotionEvent.ACTION_CANCEL:
                cancelGesture();
                break;
            default:
                break;
        }
        return true;
    }

    @Override
    public boolean performClick() {
        super.performClick();
        return true;
    }

    private void cancelGesture() {
        if (activePointer < 0) return;
        sendTouch(MotionEvent.ACTION_CANCEL, activePointer, -1, 0, 0, android.os.SystemClock.uptimeMillis());
        activePointer = -1;
    }

    private void sendTouch(int action, int id, int next, float x, float y, long timestamp) {
        Atlas current = atlas;
        int generation = tabGeneration;
        int selection = selectionGeneration;
        queueEvent(() -> {
            int index = glassRenderer.touch(current, action, id, next, x, y, timestamp);
            if (index >= 0) post(() -> {
                if (generation == tabGeneration && selection == selectionGeneration) selectFromUser(index);
            });
        });
        requestRender();
    }

    private void selectFromUser(int index) {
        if (selected == index) return;
        selected = index;
        sendTabEvent(index, AccessibilityEvent.TYPE_VIEW_SELECTED);
        sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
        selectionChanged.accept(index);
    }

    @Override
    public AccessibilityNodeProvider getAccessibilityNodeProvider() {
        return accessibility;
    }

    private final AccessibilityNodeProvider accessibility = new AccessibilityNodeProvider() {
        @Override
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
            if (id == View.NO_ID) {
                AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(LiquidGlassView.this);
                onInitializeAccessibilityNodeInfo(info);
                info.setCollectionInfo(AccessibilityNodeInfo.CollectionInfo.obtain(
                        1, tabs.size(), false, AccessibilityNodeInfo.CollectionInfo.SELECTION_MODE_SINGLE));
                for (int i = 0; i < tabs.size(); i++) info.addChild(LiquidGlassView.this, i);
                return info;
            }
            if (id < 0 || id >= tabs.size()) return null;
            AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain();
            info.setPackageName(getContext().getPackageName());
            info.setClassName("android.widget.Button");
            info.setSource(LiquidGlassView.this, id);
            info.setParent(LiquidGlassView.this);
            info.setText(tabs.get(id).label);
            info.setEnabled(isEnabled());
            info.setVisibleToUser(isShown());
            info.setFocusable(true);
            info.setClickable(true);
            info.setSelected(id == selected);
            info.setAccessibilityFocused(id == accessibilityFocus);
            info.addAction(AccessibilityNodeInfo.ACTION_CLICK);
            info.addAction(id == accessibilityFocus ? AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS
                                                     : AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS);
            Rect bounds = tabBounds(id);
            info.setBoundsInParent(bounds);
            int[] location = new int[2];
            getLocationOnScreen(location);
            bounds.offset(location[0], location[1]);
            info.setBoundsInScreen(bounds);
            return info;
        }

        @Override
        public boolean performAction(int id, int action, Bundle arguments) {
            if (id == View.NO_ID) return performAccessibilityAction(action, arguments);
            if (id < 0 || id >= tabs.size() || !isEnabled()) return false;
            if (action == AccessibilityNodeInfo.ACTION_CLICK) {
                if (id != selected) {
                    setSelectedTab(id);
                    sendTabEvent(id, AccessibilityEvent.TYPE_VIEW_SELECTED);
                    selectionChanged.accept(id);
                }
                return true;
            }
            if (action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS && accessibilityFocus != id) {
                if (accessibilityFocus != View.NO_ID) {
                    sendTabEvent(accessibilityFocus, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                }
                accessibilityFocus = id;
                sendTabEvent(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED);
                return true;
            }
            if (action == AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS && accessibilityFocus == id) {
                accessibilityFocus = View.NO_ID;
                sendTabEvent(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                return true;
            }
            return false;
        }

        @Override
        public AccessibilityNodeInfo findFocus(int focus) {
            return focus == AccessibilityNodeInfo.FOCUS_ACCESSIBILITY && accessibilityFocus != View.NO_ID
                    ? createAccessibilityNodeInfo(accessibilityFocus) : null;
        }
    };

    private Rect tabBounds(int index) {
        float dp = density(), outer = 40f * dp;
        float step = (getWidth() - 2f * outer) / tabs.size();
        int cell = getLayoutDirection() == LAYOUT_DIRECTION_RTL ? tabs.size() - 1 - index : index;
        float center = getHeight() / 2f;
        return new Rect(Math.round(outer + cell * step), Math.round(center - 38f * dp),
                Math.round(outer + (cell + 1) * step), Math.round(center + 38f * dp));
    }

    private void sendTabEvent(int index, int type) {
        if (getParent() == null || accessibilityManager == null || !accessibilityManager.isEnabled()) {
            return;
        }
        AccessibilityEvent event = AccessibilityEvent.obtain(type);
        event.setPackageName(getContext().getPackageName());
        event.setClassName("android.widget.Button");
        event.setSource(this, index);
        event.getText().add(tabs.get(index).label);
        getParent().requestSendAccessibilityEvent(this, event);
    }

    private record Atlas(int count, ByteBuffer pixels) {}
    private record Material(float tint, float blur) {}
    private record Viewport(float density, boolean rtl, boolean dark) {}

    private final class GlassRenderer implements Renderer {
        private long handle;
        private long uploadedRevision = -1;
        private Atlas uploadedAtlas;
        private int width;
        private int height;

        @Override
        public void onSurfaceCreated(GL10 gl, EGLConfig config) {
            dispose();
            handle = nativeCreate();
        }

        @Override
        public void onSurfaceChanged(GL10 gl, int width, int height) {
            this.width = width;
            this.height = height;
        }

        @Override
        public void onDrawFrame(GL10 gl) {
            Atlas current = atlas;
            Viewport view = viewport;
            Material style = material;
            if (current == null || view == null || width < 1 || height < 1) return;
            synchronized (backdropLock) {
                if (backdropPixels == null) return;
                if (uploadedRevision != backdropRevision) {
                    nativeBackdrop(handle, backdropWidth, backdropHeight, backdropPixels);
                    uploadedRevision = backdropRevision;
                }
            }
            if (uploadedAtlas != current) {
                nativeTabs(handle, current.count(), Math.min(selected, current.count() - 1),
                        current.count() * TILE_WIDTH,
                        TILE_HEIGHT, current.pixels());
                uploadedAtlas = current;
            }
            boolean animating = nativeFrame(handle, width, height, view.density(), current.count(),
                    view.rtl(), view.dark(), style.tint(), style.blur(), immersiveLight,
                    System.nanoTime());
            if (animating) postOnAnimation(LiquidGlassView.this::requestRender);
        }

        void select(Atlas current, int index) {
            if (handle != 0 && uploadedAtlas == current) nativeSelect(handle, index);
        }

        int touch(Atlas current, int action, int id, int next, float x, float y, long timestamp) {
            if (handle == 0 || current == null || uploadedAtlas != current) return -1;
            return nativeTouch(handle, action, id, next, x, y, timestamp);
        }

        void dispose() {
            if (handle != 0) nativeDispose(handle);
            handle = 0;
            uploadedRevision = -1;
            uploadedAtlas = null;
        }
    }

    private static native long nativeCreate();
    private static native void nativeDispose(long handle);
    private static native void nativeBackdrop(long handle, int width, int height, ByteBuffer pixels);
    private static native void nativeTabs(long handle, int count, int selected, int width, int height,
                                          ByteBuffer pixels);
    private static native void nativeSelect(long handle, int selected);
    private static native boolean nativeFrame(long handle, int width, int height, float density,
            int count, boolean rtl, boolean dark, float tint, float blur, boolean immersiveLight,
            long timestamp);
    private static native int nativeTouch(long handle, int action, int id, int next, float x, float y,
            long timestamp);
}
