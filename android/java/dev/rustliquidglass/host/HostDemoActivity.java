package dev.rustliquidglass.host;

import android.app.Activity;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.RadioButton;
import android.widget.RadioGroup;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Switch;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;
import java.util.function.IntConsumer;

public class HostDemoActivity extends Activity {
    private static final int MATCH = LinearLayout.LayoutParams.MATCH_PARENT;
    private static final int WRAP = LinearLayout.LayoutParams.WRAP_CONTENT;
    private static final int INK = 0xff182538;
    private static final int SECONDARY = 0xff455469;
    private static final int ACCENT = 0xff315c9c;
    private static final int MAX_BLUR_DP = 24;

    private static final String[] LABELS = {"首页", "探索", "收藏", "动态", "我的"};
    private static final int[] ICONS = {
            android.R.drawable.ic_menu_agenda,
            android.R.drawable.ic_menu_compass,
            android.R.drawable.btn_star_big_on,
            android.R.drawable.ic_menu_recent_history,
            android.R.drawable.ic_menu_myplaces
    };
    private static final String[][] CARDS = {
            {"晨间咖啡", "街角花店", "周末市集", "书店一小时", "河畔步道", "附近的展览", "入夜后的街区"},
            {"城市漫步", "蓝色海岸", "山间小径", "社区花园", "旧城地图", "工艺工作室", "夜间观星"},
            {"想去的书店", "旅行清单", "摄影取景地", "周末歌单", "手写菜单", "街头插画", "旧照片"},
            {"展览开幕", "朋友更新了路线", "市集营业时间", "附近新增书店", "摄影活动报名", "本周读书会", "步道开放"},
            {"个人资料", "我的路线", "浏览记录", "离线内容", "通知设置", "显示偏好", "关于此演示"}
    };
    private static final int[] CARD_COLORS = {
            0xffc4ddfa, 0xffffd5bf, 0xffb8e4d7, 0xffe2d5f7, 0xffffe0a1
    };

    private LiquidGlassView glass;
    private LinearLayout backdrop;
    private LinearLayout cards;
    private ScrollView scroll;
    private TextView pageTitle;
    private int tabCount = 4;
    private int selectedTab;
    private int tintPercent = 32;
    private int blurDp = 12;
    private boolean immersiveLight = true;
    private boolean backdropDirty;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (state != null) {
            tabCount = state.getInt("tabCount", tabCount);
            selectedTab = state.getInt("selectedTab", selectedTab);
            tintPercent = state.getInt("tintPercent", tintPercent);
            blurDp = state.getInt("blurDp", blurDp);
            immersiveLight = state.getBoolean("immersiveLight", immersiveLight);
        }

        FrameLayout root = new FrameLayout(this);
        root.setFitsSystemWindows(true);
        backdrop = column();
        backdrop.setBackgroundColor(0xfff2f5fa);
        root.addView(backdrop, new FrameLayout.LayoutParams(MATCH, MATCH));

        addHeader();
        scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setClipToPadding(false);
        // Leave enough trailing scroll space to bring the last card above the overlay.
        int glassHeight = dp(176);
        scroll.setPadding(dp(20), 0, dp(20), glassHeight + dp(16));
        backdrop.addView(scroll, new LinearLayout.LayoutParams(MATCH, 0, 1f));

        LinearLayout feed = column();
        scroll.addView(feed, new ScrollView.LayoutParams(MATCH, WRAP));
        addControls(feed);
        cards = column();
        feed.addView(cards, new LinearLayout.LayoutParams(MATCH, WRAP));
        showPage();

        glass = new LiquidGlassView(this);
        root.addView(glass, new FrameLayout.LayoutParams(MATCH, glassHeight, Gravity.BOTTOM));
        setContentView(root);
        glass.setBackdropSource(backdrop);
        glass.setImmersiveLightEnabled(immersiveLight);
        updateTabs();
        applyMaterial();
        glass.setOnSelectionChangedListener(this::selectPage);

        // Sample after layout and scroll have settled for this frame. The source
        // is a full-size sibling, so its capture excludes the glass surface.
        backdrop.getViewTreeObserver().addOnPreDrawListener(() -> {
            if (backdropDirty) {
                backdropDirty = false;
                glass.invalidateBackdrop();
            }
            return true;
        });
        backdrop.addOnLayoutChangeListener((view, l, t, r, b, oldL, oldT, oldR, oldB) ->
                refreshBackdrop());
        glass.addOnLayoutChangeListener((view, l, t, r, b, oldL, oldT, oldR, oldB) ->
                refreshBackdrop());
        scroll.setOnScrollChangeListener((view, x, y, oldX, oldY) -> refreshBackdrop());
        if (state != null) {
            int scrollY = state.getInt("scrollY");
            scroll.post(() -> scroll.scrollTo(0, scrollY));
        }
    }

    private void addHeader() {
        LinearLayout header = new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(dp(20), dp(12), dp(20), dp(10));
        backdrop.addView(header, new LinearLayout.LayoutParams(MATCH, WRAP));

        LinearLayout titles = column();
        header.addView(titles, new LinearLayout.LayoutParams(0, WRAP, 1f));
        titles.addView(title("液态玻璃", 25));
        pageTitle = text(LABELS[selectedTab], 15, SECONDARY);
        titles.addView(pageTitle);

        Button next = new Button(this);
        next.setText("下个标签");
        next.setTextColor(ACCENT);
        next.setBackgroundTintList(ColorStateList.valueOf(0xffe0ebfb));
        next.setOnClickListener(view -> {
            int index = (selectedTab + 1) % tabCount;
            selectPage(index);
            glass.setSelectedTab(index);
        });
        header.addView(next, new LinearLayout.LayoutParams(WRAP, WRAP));
    }

    private void addControls(LinearLayout feed) {
        LinearLayout controls = column();
        controls.setBackgroundColor(0xffffffff);
        controls.setPadding(dp(14), dp(12), dp(14), dp(8));
        feed.addView(controls, new LinearLayout.LayoutParams(MATCH, WRAP));
        controls.addView(text("标签数量", 14, INK));

        RadioGroup counts = new RadioGroup(this);
        counts.setOrientation(LinearLayout.HORIZONTAL);
        controls.addView(counts, new LinearLayout.LayoutParams(MATCH, WRAP));
        for (int count = 3; count <= 5; count++) {
            RadioButton option = new RadioButton(this);
            option.setId(View.generateViewId());
            option.setText(count + " 个");
            option.setTextColor(INK);
            option.setButtonTintList(ColorStateList.valueOf(ACCENT));
            int choice = count;
            counts.addView(option, new RadioGroup.LayoutParams(0, WRAP, 1f));
            if (tabCount == count) {
                counts.check(option.getId());
            }
            option.setOnClickListener(view -> changeTabCount(choice));
        }

        addSlider(controls, "染色", "%", 100, tintPercent, value -> tintPercent = value);
        addSlider(controls, "模糊", " dp", MAX_BLUR_DP, blurDp, value -> blurDp = value);

        Switch light = new Switch(this);
        light.setText("沉浸光感");
        light.setTextColor(INK);
        light.setChecked(immersiveLight);
        light.setOnCheckedChangeListener((button, enabled) -> {
            immersiveLight = enabled;
            glass.setImmersiveLightEnabled(enabled);
        });
        controls.addView(light, new LinearLayout.LayoutParams(MATCH, dp(48)));
    }

    private void addSlider(LinearLayout controls, String name, String unit, int max,
                           int initialValue, IntConsumer onChange) {
        TextView label = text(name + " " + initialValue + unit, 14, INK);
        SeekBar slider = new SeekBar(this);
        slider.setId(View.generateViewId());
        slider.setMax(max);
        slider.setProgress(initialValue);
        slider.setProgressTintList(ColorStateList.valueOf(ACCENT));
        slider.setProgressBackgroundTintList(ColorStateList.valueOf(0xffd5dfec));
        slider.setThumbTintList(ColorStateList.valueOf(ACCENT));
        slider.setContentDescription(name);
        label.setLabelFor(slider.getId());
        controls.addView(label);
        controls.addView(slider, new LinearLayout.LayoutParams(MATCH, dp(40)));
        slider.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser) {
                label.setText(name + " " + progress + unit);
                onChange.accept(progress);
                applyMaterial();
            }

            @Override
            public void onStartTrackingTouch(SeekBar seekBar) {}

            @Override
            public void onStopTrackingTouch(SeekBar seekBar) {
                refreshBackdrop();
            }
        });
    }

    private void changeTabCount(int count) {
        if (tabCount == count) {
            return;
        }
        tabCount = count;
        selectPage(Math.min(selectedTab, count - 1));
        updateTabs();
        refreshBackdrop();
    }

    private void updateTabs() {
        List<LiquidGlassView.Tab> tabs = new ArrayList<>(tabCount);
        for (int i = 0; i < tabCount; i++) {
            tabs.add(new LiquidGlassView.Tab(LABELS[i], getDrawable(ICONS[i])));
        }
        glass.setTabs(tabs, selectedTab);
    }

    private void selectPage(int index) {
        // Both input paths update the host here. Only the native button commands
        // the glass, so a glass selection never calls back into its own setter.
        if (index < 0 || index >= tabCount || index == selectedTab) {
            return;
        }
        selectedTab = index;
        showPage();
        refreshBackdrop();
    }

    private void showPage() {
        pageTitle.setText(LABELS[selectedTab]);
        cards.removeAllViews();
        String[] items = CARDS[selectedTab];
        for (int i = 0; i < items.length; i++) {
            TextView card = title(items[i], 22);
            card.setGravity(Gravity.CENTER_VERTICAL);
            card.setPadding(dp(20), dp(12), dp(20), dp(12));
            card.setMinHeight(dp(112));
            card.setBackgroundColor(CARD_COLORS[(i + selectedTab) % CARD_COLORS.length]);
            LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(MATCH, WRAP);
            layout.topMargin = dp(12);
            cards.addView(card, layout);
        }
    }

    private void applyMaterial() {
        glass.setMaterial(tintPercent / 100f, blurDp);
        refreshBackdrop();
    }

    private void refreshBackdrop() {
        if (!backdropDirty) {
            backdropDirty = true;
            backdrop.postInvalidateOnAnimation();
        }
    }

    private LinearLayout column() {
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        return layout;
    }

    private TextView title(String value, int sp) {
        TextView view = text(value, sp, INK);
        view.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        return view;
    }

    private TextView text(String value, int sp, int color) {
        TextView view = new TextView(this);
        view.setText(value);
        view.setTextSize(sp);
        view.setTextColor(color);
        return view;
    }

    private int dp(float value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    @Override
    protected void onResume() {
        super.onResume();
        glass.onResume();
        refreshBackdrop();
    }

    @Override
    protected void onPause() {
        glass.onPause();
        super.onPause();
    }

    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putInt("tabCount", tabCount);
        state.putInt("selectedTab", selectedTab);
        state.putInt("tintPercent", tintPercent);
        state.putInt("blurDp", blurDp);
        state.putBoolean("immersiveLight", immersiveLight);
        state.putInt("scrollY", scroll.getScrollY());
    }
}
