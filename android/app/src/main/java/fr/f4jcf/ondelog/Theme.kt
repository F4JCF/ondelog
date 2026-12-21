package fr.f4jcf.ondelog

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/** Couleurs reprises du thème « graphite » de l'appli PC (theme.rs), plus soleil et nuit. */
data class Pal(
    val bg: Color, val panel: Color, val widget: Color, val border: Color, val text: Color, val muted: Color,
    val accent: Color, val call: Color, val green: Color, val amber: Color, val red: Color, val onAmber: Color,
    val dark: Boolean,
)

val GRAPHITE = Pal(
    Color(29, 35, 43), Color(33, 40, 49), Color(40, 48, 58), Color(80, 92, 107), Color(236, 239, 242),
    Color(170, 180, 192), Color(92, 156, 228), Color(240, 150, 48), Color(88, 196, 96), Color(247, 190, 92),
    Color(240, 84, 72), Color(30, 22, 8), true,
)
val SOLEIL = Pal(
    Color.White, Color(250, 250, 248), Color.White, Color(20, 20, 20), Color.Black, Color(55, 55, 55),
    Color(0, 60, 200), Color(205, 70, 0), Color(0, 115, 0), Color(255, 214, 0), Color(200, 0, 0), Color.Black, false,
)
val NUIT = Pal(
    Color(8, 2, 2), Color(14, 4, 4), Color(24, 6, 6), Color(110, 20, 16), Color(230, 70, 55), Color(150, 50, 40),
    Color(200, 45, 30), Color(235, 90, 40), Color(200, 120, 40), Color(220, 120, 40), Color(255, 40, 30),
    Color(20, 4, 4), true,
)

fun palette(name: String) = when (name) {
    "soleil" -> SOLEIL
    "nuit" -> NUIT
    else -> GRAPHITE
}

val LocalPal = staticCompositionLocalOf { GRAPHITE }

@Composable
fun OndeTheme(p: Pal, content: @Composable () -> Unit) {
    val scheme = if (p.dark) darkColorScheme(
        primary = p.accent, onPrimary = p.bg, secondary = p.amber, onSecondary = p.onAmber, background = p.bg,
        onBackground = p.text, surface = p.panel, onSurface = p.text, surfaceVariant = p.widget,
        onSurfaceVariant = p.muted, outline = p.border, error = p.red,
        surfaceContainer = p.panel, surfaceContainerHigh = p.widget, surfaceContainerHighest = p.widget,
        surfaceContainerLow = p.panel, secondaryContainer = p.widget, onSecondaryContainer = p.amber,
    ) else lightColorScheme(
        primary = p.accent, onPrimary = Color.White, secondary = p.amber, onSecondary = p.onAmber, background = p.bg,
        onBackground = p.text, surface = p.panel, onSurface = p.text, surfaceVariant = Color(235, 235, 235),
        onSurfaceVariant = p.muted, outline = p.border, error = p.red,
        secondaryContainer = Color(255, 214, 0), onSecondaryContainer = Color.Black,
    )
    androidx.compose.runtime.CompositionLocalProvider(LocalPal provides p) {
        MaterialTheme(colorScheme = scheme, content = content)
    }
}
