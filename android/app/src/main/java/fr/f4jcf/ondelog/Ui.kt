package fr.f4jcf.ondelog

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Panneau titré, comme les panneaux de l'appli PC (theme::titled) */
@Composable
fun Panel(title: String, modifier: Modifier = Modifier, right: @Composable RowScope.() -> Unit = {}, content: @Composable ColumnScope.() -> Unit) {
    val p = LocalPal.current
    Surface(
        modifier = modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
        color = p.panel, shape = RoundedCornerShape(8.dp), border = BorderStroke(1.dp, p.border),
    ) {
        Column {
            Row(
                Modifier.fillMaxWidth().background(p.widget).padding(horizontal = 10.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(title.uppercase(), color = p.muted, fontSize = 12.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.sp,
                    modifier = Modifier.weight(1f))
                right()
            }
            Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp), content = content)
        }
    }
}

@Composable
fun Field(
    label: String, value: String, onChange: (String) -> Unit, modifier: Modifier = Modifier,
    caps: Boolean = false, number: Boolean = false, password: Boolean = false, mono: Boolean = false,
    big: Boolean = false, color: Color? = null, ime: ImeAction = ImeAction.Next, onDone: (() -> Unit)? = null,
    singleLine: Boolean = true,
) {
    val p = LocalPal.current
    OutlinedTextField(
        value = value, onValueChange = onChange, label = { Text(label) }, singleLine = singleLine,
        modifier = modifier,
        textStyle = TextStyle(
            fontSize = if (big) 32.sp else 18.sp, fontWeight = if (big) FontWeight.Bold else FontWeight.Normal,
            fontFamily = if (mono || big) FontFamily.Monospace else FontFamily.Default, color = color ?: p.text,
        ),
        keyboardOptions = KeyboardOptions(
            capitalization = if (caps) KeyboardCapitalization.Characters else KeyboardCapitalization.Sentences,
            autoCorrectEnabled = !caps && !number && !password,
            keyboardType = when {
                password -> KeyboardType.Password
                number -> KeyboardType.Decimal
                caps -> KeyboardType.Ascii
                else -> KeyboardType.Text
            },
            imeAction = ime,
        ),
        keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { onDone?.invoke() }, onGo = { onDone?.invoke() }),
        visualTransformation = if (password) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = p.accent, unfocusedBorderColor = p.border, focusedLabelColor = p.accent,
            unfocusedLabelColor = p.muted, cursorColor = p.accent,
        ),
    )
}

@Composable
fun Chip(text: String, selected: Boolean, onClick: () -> Unit) {
    val p = LocalPal.current
    FilterChip(
        selected = selected, onClick = onClick, label = { Text(text, fontSize = 15.sp, fontWeight = FontWeight.Bold) },
        colors = FilterChipDefaults.filterChipColors(
            selectedContainerColor = p.amber, selectedLabelColor = p.onAmber, containerColor = p.widget, labelColor = p.text,
        ),
        border = FilterChipDefaults.filterChipBorder(enabled = true, selected = selected, borderColor = p.border),
    )
}

@Composable
fun Muted(text: String, modifier: Modifier = Modifier) {
    Text(text, color = LocalPal.current.muted, fontSize = 13.sp, modifier = modifier)
}
