package com.remotevoice.app

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.View

/** 单笔书写。笔尖和普通手指均可操作，启用仅笔时过滤手掌与手指。 */
internal class MirrorSurface(context: Context, attrs: AttributeSet) : View(context, attrs) {
    var write: ((Boolean, DesktopRect.Point) -> Unit)? = null
    var penOnly = false
        set(value) {
            lift()
            field = value
        }
    private var frame: Bitmap? = null
    private var area: DesktopRect? = null
    private val destination = RectF()
    private var pointer = -1
    private var last: DesktopRect.Point? = null
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
    private val cursor = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.rv_amber)
        style = Paint.Style.STROKE
        strokeWidth = resources.displayMetrics.density * 1.5f
    }

    fun show(bitmap: Bitmap?) {
        val resize = bitmap == null || frame?.width != bitmap.width || frame?.height != bitmap.height
        frame = bitmap
        if (resize) updateArea()
        invalidate()
    }

    fun lift() {
        last?.let { write?.invoke(false, it) }
        last = null
        pointer = -1
        invalidate()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        updateArea()
    }

    private fun updateArea() {
        lift()
        area = frame?.let { DesktopRect.fit(width, height, it.width, it.height) }
        area?.let { destination.set(it.left, it.top, it.left + it.width, it.top + it.height) }
    }

    override fun onDraw(canvas: Canvas) {
        val bitmap = frame ?: return
        val r = area ?: return
        canvas.drawBitmap(bitmap, null, destination, paint)
        last?.let {
            canvas.drawCircle(r.left + it.x / 32767f * r.width, r.top + it.y / 32767f * r.height,
                6 * resources.displayMetrics.density, cursor)
        }
    }

    private fun move(x: Float, y: Float) {
        val point = area?.map(x, y) ?: return lift()
        if (point == last) return
        last = point
        write?.invoke(true, point)
        invalidate()
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (frame == null || write == null) return true
        val index = event.actionIndex
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val tool = event.getToolType(index)
                val stylus = tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER
                if (pointer == -1 && (stylus || (!penOnly && event.actionMasked == MotionEvent.ACTION_DOWN))) {
                    pointer = event.getPointerId(index)
                    move(event.getX(index), event.getY(index))
                }
            }
            MotionEvent.ACTION_MOVE -> {
                if (pointer == -1) return true
                val i = event.findPointerIndex(pointer)
                if (i < 0) {
                    lift()
                    return true
                }
                // 系统可能合并笔迹采样，按时间顺序还原弯曲轨迹。
                for (sample in 0 until event.historySize) {
                    move(event.getHistoricalX(i, sample), event.getHistoricalY(i, sample))
                    if (pointer == -1) return true
                }
                move(event.getX(i), event.getY(i))
            }
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP -> {
                if (event.getPointerId(index) == pointer) {
                    move(event.getX(index), event.getY(index))
                    lift()
                }
            }
            MotionEvent.ACTION_CANCEL -> lift()
        }
        return true
    }
}
