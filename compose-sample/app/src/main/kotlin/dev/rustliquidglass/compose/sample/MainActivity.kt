package dev.rustliquidglass.compose.sample

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.rustliquidglass.host.LiquidGlassView
import kotlin.math.roundToInt

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val lightBars = SystemBarStyle.light(0x00000000, 0xffe6edf6.toInt())
        enableEdgeToEdge(statusBarStyle = lightBars, navigationBarStyle = lightBars)
        setContent {
            MaterialTheme(colorScheme = lightColorScheme(primary = Color(0xff245c83))) {
                GlassSample()
            }
        }
    }
}

private val glassHeight = 176.dp
private val paper = Color(0xfff1f5fa)
private val ink = Color(0xff172e41)

@Composable
private fun GlassSample() {
    var selected by rememberSaveable { mutableIntStateOf(0) }
    var tint by rememberSaveable { mutableFloatStateOf(0.32f) }
    var blur by rememberSaveable { mutableFloatStateOf(8f) }
    var immersiveLight by rememberSaveable { mutableStateOf(true) }
    var showMaterial by rememberSaveable { mutableStateOf(false) }
    var glass by remember { mutableStateOf<LiquidGlassView?>(null) }
    var viewport by remember { mutableStateOf(IntSize.Zero) }
    val page = pages[selected]
    val scroll = key(selected) { rememberScrollState() }

    Box(Modifier.fillMaxSize().background(paper).windowInsetsPadding(WindowInsets.safeDrawing)) {
        ComposeBackdrop(
            glass = glass,
            viewport = viewport,
            scroll = scroll,
        ) { captureModifier ->
            Column(captureModifier.fillMaxSize().background(paper)) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = page.label,
                        color = ink,
                        style = MaterialTheme.typography.headlineMedium,
                        modifier = Modifier.semantics { heading() },
                    )
                    TextButton(onClick = { showMaterial = true }) { Text("玻璃设置") }
                }
                Feed(page, scroll)
            }
        }

        AndroidView(
            modifier = Modifier.align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(glassHeight)
                .onSizeChanged { viewport = it },
            factory = { context ->
                LiquidGlassView(context).apply {
                    // Keep the Compose page visible through transparent pixels outside the glass.
                    setZOrderOnTop(true)
                    val tabs = pages.map { page ->
                        LiquidGlassView.Tab(page.label, checkNotNull(context.getDrawable(page.icon)))
                    }
                    setTabs(tabs, selected)
                    setOnSelectionChangedListener { selected = it }
                    glass = this
                }
            },
            update = { view ->
                if (view.selectedTab != selected) view.setSelectedTab(selected)
                view.setMaterial(tint, blur)
                view.setImmersiveLightEnabled(immersiveLight)
            },
        )
    }

    glass?.let { view ->
        LifecycleResumeEffect(view) {
            view.onResume()
            onPauseOrDispose { view.onPause() }
        }
    }

    if (showMaterial) {
        AlertDialog(
            onDismissRequest = { showMaterial = false },
            title = { Text("玻璃设置") },
            text = {
                Column {
                    Text("染色不透明度 ${(tint * 100).roundToInt()}%")
                    Slider(
                        value = tint,
                        onValueChange = { tint = it },
                        modifier = Modifier.semantics { contentDescription = "染色不透明度" },
                    )
                    Text("模糊 ${blur.roundToInt()} dp")
                    Slider(
                        value = blur,
                        onValueChange = { blur = it },
                        valueRange = 0f..24f,
                        modifier = Modifier.semantics { contentDescription = "模糊半径" },
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("沉浸光感")
                        Switch(
                            checked = immersiveLight,
                            onCheckedChange = { immersiveLight = it },
                            modifier = Modifier.semantics { contentDescription = "沉浸光感" },
                        )
                    }
                }
            },
            confirmButton = { TextButton(onClick = { showMaterial = false }) { Text("完成") } },
        )
    }
}

@Composable
private fun Feed(page: Page, scroll: ScrollState) {
    Column(
        modifier = Modifier.fillMaxWidth()
            .verticalScroll(scroll)
            .padding(horizontal = 20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        page.entries.forEachIndexed { index, entry ->
            val color = page.colors[index % page.colors.size]
            Row(
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(color),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f).padding(horizontal = 17.dp, vertical = 22.dp)) {
                    Text(entry, color = ink, style = MaterialTheme.typography.titleLarge)
                    Text(page.subtitle, color = ink, style = MaterialTheme.typography.bodyMedium)
                }
                Canvas(Modifier.size(width = 100.dp, height = 82.dp)) {
                    val stroke = ink.copy(alpha = 0.34f)
                    for (stripe in 0..6) {
                        val x = stripe * size.width / 7
                        drawLine(stroke, Offset(x, size.height), Offset(x + 38.dp.toPx(), 0f), 2.dp.toPx())
                    }
                }
            }
        }
        Spacer(Modifier.height(glassHeight))
    }
}

private data class Page(
    val label: String,
    val icon: Int,
    val subtitle: String,
    val colors: List<Color>,
    val entries: List<String>,
)

private val pages = listOf(
    Page(
        "首页", android.R.drawable.ic_menu_agenda, "街区指南",
        listOf(Color(0xffb9dbf4), Color(0xfff8d3ae), Color(0xffbddfd3)),
        listOf("晨间咖啡", "街角花店", "周末市集", "书店一小时", "河畔晚风",
            "街巷壁画", "老车站", "附近的展览", "露台晚餐", "入夜后的街区"),
    ),
    Page(
        "探索", android.R.drawable.ic_menu_compass, "步行路线",
        listOf(Color(0xffb6dfcc), Color(0xfff6d79b), Color(0xffbdccf8)),
        listOf("蓝色海岸", "山间小径", "社区花园", "旧城地图", "南岸码头",
            "工艺工作室", "斜坡上的小屋", "木桥和溪流", "旧厂房", "夜间观星"),
    ),
    Page(
        "收藏", android.R.drawable.btn_star_big_on, "稍后再看",
        listOf(Color(0xfff5c7d0), Color(0xffd8c9f4), Color(0xffb9dedb)),
        listOf("想去的书店", "旅行清单", "摄影取景地", "周末歌单", "手写菜单",
            "街头插画", "旧照片", "山顶日落", "陶艺展", "植物图鉴"),
    ),
    Page(
        "动态", android.R.drawable.ic_menu_recent_history, "近期更新",
        listOf(Color(0xffc3d2fd), Color(0xffedc5ac), Color(0xffdaebad)),
        listOf("展览开幕", "路线更新", "市集营业时间", "新开的书店", "摄影活动",
            "本周读书会", "步道开放", "雨天活动", "图书馆新展", "旅行放映会"),
    ),
)
