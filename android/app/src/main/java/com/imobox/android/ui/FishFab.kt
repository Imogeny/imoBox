package com.imobox.android.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Surface
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.imobox.android.vpn.VpnRunState

/**
 * Compact NekoBox-style centered circular fish start/stop button.
 *
 * Smoothly cross-fades its circular gradient, fish body tint, and 4-point star eye
 * between Stopped (warm sand + sage fish) and Running (deep midnight ocean + sky fish),
 * with a lightweight sweep-arc & gentle breathing pulse ONLY while connecting.
 */
@Composable
fun FishConnectButton(
    state: VpnRunState,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 60.dp,
) {
    val isRunning = state == VpnRunState.RUNNING
    val isStarting = state == VpnRunState.STARTING

    val colorAnimSpec = tween<Color>(durationMillis = 520, easing = FastOutSlowInEasing)

    val bgStart by animateColorAsState(
        targetValue = when {
            isRunning -> Color(0xFF0B1324)
            isStarting -> Color(0xFF1A3359)
            else -> Color(0xFFF7F1E5)
        },
        animationSpec = colorAnimSpec,
        label = "fishBgStart",
    )
    val bgEnd by animateColorAsState(
        targetValue = when {
            isRunning -> Color(0xFF193763)
            isStarting -> Color(0xFF2563EB)
            else -> Color(0xFFE7DCC7)
        },
        animationSpec = colorAnimSpec,
        label = "fishBgEnd",
    )
    val ringColor by animateColorAsState(
        targetValue = when {
            isRunning -> Color(0xFF38BDF8).copy(alpha = 0.55f)
            isStarting -> Color(0xFF93C5FD).copy(alpha = 0.45f)
            else -> Color(0xFFD5C9B4)
        },
        animationSpec = colorAnimSpec,
        label = "fishRingColor",
    )
    val fishBodyColor by animateColorAsState(
        targetValue = when {
            isRunning -> Color(0xFFA8D0F0)
            isStarting -> Color(0xFFBAE6FD)
            else -> Color(0xFF729178)
        },
        animationSpec = colorAnimSpec,
        label = "fishBodyColor",
    )
    val starEyeColor by animateColorAsState(
        targetValue = when {
            isRunning -> Color(0xFFF5A524)
            isStarting -> Color(0xFFFBBF24)
            else -> Color(0xFFDA902B)
        },
        animationSpec = colorAnimSpec,
        label = "fishStarEyeColor",
    )

    val elevation by animateDpAsState(
        targetValue = if (isRunning) 10.dp else 5.dp,
        animationSpec = tween(320),
        label = "fishElevation",
    )

    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val pressScale by animateFloatAsState(
        targetValue = if (pressed) 0.90f else 1.0f,
        animationSpec = spring(
            dampingRatio = Spring.DampingRatioMediumBouncy,
            stiffness = Spring.StiffnessMedium,
        ),
        label = "fishPressScale",
    )

    // Infinite animation runs ONLY while STARTING -> zero idle CPU/GPU overhead
    var spinAngle = 0f
    var pulseScale = 1f
    if (isStarting) {
        val infinite = rememberInfiniteTransition(label = "fishStartingAnim")
        val angle by infinite.animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = 1050, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "fishSpinAngle",
        )
        val pulse by infinite.animateFloat(
            initialValue = 0.94f,
            targetValue = 1.05f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = 680, easing = FastOutSlowInEasing),
                repeatMode = RepeatMode.Reverse,
            ),
            label = "fishPulseScale",
        )
        spinAngle = angle
        pulseScale = pulse
    }

    val desc = when (state) {
        VpnRunState.RUNNING -> "断开 VPN"
        VpnRunState.STARTING -> "停止连接"
        else -> "连接 VPN"
    }

    Surface(
        modifier = modifier
            .size(size)
            .scale(pressScale)
            .semantics { contentDescription = desc },
        shape = CircleShape,
        shadowElevation = elevation,
        color = Color.Transparent,
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .clip(CircleShape)
                .clickable(
                    interactionSource = interactionSource,
                    indication = ripple(bounded = true, color = Color.White),
                    role = Role.Button,
                    onClick = onClick,
                ),
            contentAlignment = Alignment.Center,
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val w = this.size.width
                val h = this.size.height
                val radius = minOf(w, h) / 2f

                // 1. Animated circular gradient background
                drawCircle(
                    brush = Brush.linearGradient(
                        colors = listOf(bgStart, bgEnd),
                        start = Offset(0f, 0f),
                        end = Offset(w, h),
                    ),
                    radius = radius,
                )

                // 2. Subtle outer ring
                val strokePx = 1.8.dp.toPx()
                drawCircle(
                    color = ringColor,
                    radius = radius - strokePx / 2f,
                    style = Stroke(width = strokePx),
                )

                // 3. Connecting sweep arc (active only during STARTING)
                if (isStarting) {
                    val arcStroke = 2.6.dp.toPx()
                    val inset = arcStroke / 2f + 1.dp.toPx()
                    rotate(degrees = spinAngle, pivot = center) {
                        drawArc(
                            brush = Brush.sweepGradient(
                                0.0f to Color.Transparent,
                                0.65f to Color(0xFF7DD3FC),
                                1.0f to Color.White,
                            ),
                            startAngle = 0f,
                            sweepAngle = 220f,
                            useCenter = false,
                            topLeft = Offset(inset, inset),
                            size = Size(w - inset * 2f, h - inset * 2f),
                            style = Stroke(width = arcStroke, cap = StrokeCap.Round),
                        )
                    }
                }

                // 4. Geometric imoBox fish silhouette + 4-point star eye
                withTransform({
                    scale(scaleX = pulseScale, scaleY = pulseScale, pivot = center)
                }) {
                    // Swallow-tail chevron (left side) meeting the body pinch point at (0.365, 0.50)
                    val tailPath = Path().apply {
                        moveTo(w * 0.175f, h * 0.315f)
                        lineTo(w * 0.365f, h * 0.50f)
                        lineTo(w * 0.175f, h * 0.685f)
                        lineTo(w * 0.242f, h * 0.50f)
                        close()
                    }
                    drawPath(path = tailPath, color = fishBodyColor)

                    // Smooth teardrop/almond fish body (pinch 0.365 -> rounded nose 0.835)
                    val bodyPath = Path().apply {
                        moveTo(w * 0.365f, h * 0.50f)
                        cubicTo(
                            w * 0.485f, h * 0.275f,
                            w * 0.835f, h * 0.315f,
                            w * 0.835f, h * 0.50f,
                        )
                        cubicTo(
                            w * 0.835f, h * 0.685f,
                            w * 0.485f, h * 0.725f,
                            w * 0.365f, h * 0.50f,
                        )
                        close()
                    }
                    drawPath(path = bodyPath, color = fishBodyColor)

                    // Iconic golden 4-point concave star eye
                    val cx = w * 0.682f
                    val cy = h * 0.50f
                    val outerR = w * 0.088f
                    val innerR = w * 0.028f
                    val starPath = Path().apply {
                        moveTo(cx, cy - outerR)
                        quadraticTo(cx + innerR * 0.55f, cy - innerR * 0.55f, cx + outerR, cy)
                        quadraticTo(cx + innerR * 0.55f, cy + innerR * 0.55f, cx, cy + outerR)
                        quadraticTo(cx - innerR * 0.55f, cy + innerR * 0.55f, cx - outerR, cy)
                        quadraticTo(cx - innerR * 0.55f, cy - innerR * 0.55f, cx, cy - outerR)
                        close()
                    }
                    drawPath(path = starPath, color = starEyeColor)
                }
            }
        }
    }
}
