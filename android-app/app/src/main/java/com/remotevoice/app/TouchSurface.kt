package com.remotevoice.app

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.util.AttributeSet
import android.view.MotionEvent
import android.widget.TextView

/** 只把本区域的手指交给识别器，左右键由父布局分派到独立控件。 */
internal class TouchSurface(context: Context, attrs: AttributeSet) : TextView(context, attrs) {
    private val density = resources.displayMetrics.density
    private val paintDot = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.rv_amber) }
    private var contacts = emptyList<PadInput.Point>()
    var input: PadInput? = null

    override fun onDraw(canvas: Canvas) {
        if (contacts.isEmpty()) super.onDraw(canvas)
        for (p in contacts) {
            paintDot.alpha = 35
            canvas.drawCircle(p.x * density, p.y * density, 28 * density, paintDot)
            paintDot.alpha = 240
            canvas.drawCircle(p.x * density, p.y * density, 5 * density, paintDot)
        }
    }

    fun clear() {
        contacts = emptyList()
        invalidate()
    }

    init {
        isClickable = true
    }

    override fun performClick(): Boolean {
        super.performClick()
        input?.click(PadInput.LEFT)
        return true
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val target = input ?: return false
        val action = when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> PadInput.Action.DOWN
            MotionEvent.ACTION_POINTER_DOWN -> PadInput.Action.SECOND
            MotionEvent.ACTION_MOVE -> PadInput.Action.MOVE
            MotionEvent.ACTION_POINTER_UP -> PadInput.Action.LIFT
            MotionEvent.ACTION_UP -> PadInput.Action.UP
            MotionEvent.ACTION_CANCEL -> PadInput.Action.CANCEL
            else -> return true
        }
        val points = List(event.pointerCount.coerceAtMost(2)) {
            PadInput.Point(event.getX(it) / density, event.getY(it) / density)
        }
        contacts = when (action) {
            PadInput.Action.DOWN, PadInput.Action.MOVE, PadInput.Action.SECOND -> points
            else -> emptyList()
        }
        invalidate()
        target.touch(action, event.eventTime, points.first(), points.getOrNull(1)) { performClick() }
        return true
    }
}
