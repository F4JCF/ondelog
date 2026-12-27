package fr.f4jcf.ondelog

import java.sql.Connection
import java.sql.DriverManager

/** Sql sur sqlite-jdbc, pour les tests sur PC */
class JdbcSql(path: String) : Sql {
    private val c: Connection = DriverManager.getConnection("jdbc:sqlite:$path")
    private val lock = Any()
    private var depth = 0

    override fun exec(sql: String, vararg args: Any?) {
        synchronized(lock) {
            c.prepareStatement(sql).use { st ->
                args.forEachIndexed { i, a -> st.setObject(i + 1, if (a is Boolean) (if (a) 1L else 0L) else a) }
                st.execute()
            }
        }
    }

    override fun query(sql: String, vararg args: Any?): List<Array<Any?>> = synchronized(lock) {
        c.prepareStatement(sql).use { st ->
            args.forEachIndexed { i, a -> st.setObject(i + 1, a) }
            st.executeQuery().use { rs ->
                val n = rs.metaData.columnCount
                val out = ArrayList<Array<Any?>>()
                while (rs.next()) out += Array(n) { rs.getObject(it + 1) }
                out
            }
        }
    }

    override fun <T> tx(block: () -> T): T = synchronized(lock) {
        if (depth > 0) return block()
        c.autoCommit = false
        depth++
        try {
            val r = block()
            c.commit()
            r
        } catch (e: Throwable) {
            c.rollback(); throw e
        } finally {
            depth--
            c.autoCommit = true
        }
    }
}
