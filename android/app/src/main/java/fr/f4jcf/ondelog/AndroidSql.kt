package fr.f4jcf.ondelog

import android.content.Context
import android.database.Cursor
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper

/** SQLite d'Android derrière l'interface Sql (un seul accès, protégé par un verrou). */
class AndroidSql(ctx: Context, name: String) : Sql {
    private val helper = object : SQLiteOpenHelper(ctx, name, null, 1) {
        override fun onConfigure(db: SQLiteDatabase) {
            db.enableWriteAheadLogging()
        }
        override fun onCreate(db: SQLiteDatabase) {}
        override fun onUpgrade(db: SQLiteDatabase, o: Int, n: Int) {}
    }
    private val db: SQLiteDatabase get() = helper.writableDatabase
    private val lock = Any()

    private fun bind(args: Array<out Any?>): Array<Any?> = args.map {
        when (it) {
            is Boolean -> if (it) 1L else 0L
            is Int -> it.toLong()
            else -> it
        }
    }.toTypedArray()

    override fun exec(sql: String, vararg args: Any?) = synchronized(lock) {
        if (args.isEmpty()) db.execSQL(sql) else db.execSQL(sql, bind(args))
    }

    override fun query(sql: String, vararg args: Any?): List<Array<Any?>> = synchronized(lock) {
        val c = db.rawQuery(sql, args.map { it?.toString() }.toTypedArray())
        c.use {
            val out = ArrayList<Array<Any?>>()
            while (it.moveToNext()) {
                out += Array(it.columnCount) { i ->
                    when (it.getType(i)) {
                        Cursor.FIELD_TYPE_NULL -> null
                        Cursor.FIELD_TYPE_INTEGER -> it.getLong(i)
                        Cursor.FIELD_TYPE_FLOAT -> it.getDouble(i)
                        else -> it.getString(i)
                    }
                }
            }
            out
        }
    }

    override fun <T> tx(block: () -> T): T = synchronized(lock) {
        val d = db
        if (d.inTransaction()) return block()
        d.beginTransaction()
        try {
            val r = block()
            d.setTransactionSuccessful()
            r
        } finally {
            d.endTransaction()
        }
    }
}
