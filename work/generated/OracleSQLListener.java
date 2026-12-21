// Generated from OracleSQL.g4 by ANTLR 4.9.2
import org.antlr.v4.runtime.tree.ParseTreeListener;

/**
 * This interface defines a complete listener for a parse tree produced by
 * {@link OracleSQLParser}.
 */
public interface OracleSQLListener extends ParseTreeListener {
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#statement}.
	 * @param ctx the parse tree
	 */
	void enterStatement(OracleSQLParser.StatementContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#statement}.
	 * @param ctx the parse tree
	 */
	void exitStatement(OracleSQLParser.StatementContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#commitStmt}.
	 * @param ctx the parse tree
	 */
	void enterCommitStmt(OracleSQLParser.CommitStmtContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#commitStmt}.
	 * @param ctx the parse tree
	 */
	void exitCommitStmt(OracleSQLParser.CommitStmtContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#rollbackStmt}.
	 * @param ctx the parse tree
	 */
	void enterRollbackStmt(OracleSQLParser.RollbackStmtContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#rollbackStmt}.
	 * @param ctx the parse tree
	 */
	void exitRollbackStmt(OracleSQLParser.RollbackStmtContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#selectStmt}.
	 * @param ctx the parse tree
	 */
	void enterSelectStmt(OracleSQLParser.SelectStmtContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#selectStmt}.
	 * @param ctx the parse tree
	 */
	void exitSelectStmt(OracleSQLParser.SelectStmtContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#selectList}.
	 * @param ctx the parse tree
	 */
	void enterSelectList(OracleSQLParser.SelectListContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#selectList}.
	 * @param ctx the parse tree
	 */
	void exitSelectList(OracleSQLParser.SelectListContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#selectItem}.
	 * @param ctx the parse tree
	 */
	void enterSelectItem(OracleSQLParser.SelectItemContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#selectItem}.
	 * @param ctx the parse tree
	 */
	void exitSelectItem(OracleSQLParser.SelectItemContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#fromClause}.
	 * @param ctx the parse tree
	 */
	void enterFromClause(OracleSQLParser.FromClauseContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#fromClause}.
	 * @param ctx the parse tree
	 */
	void exitFromClause(OracleSQLParser.FromClauseContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#tableRef}.
	 * @param ctx the parse tree
	 */
	void enterTableRef(OracleSQLParser.TableRefContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#tableRef}.
	 * @param ctx the parse tree
	 */
	void exitTableRef(OracleSQLParser.TableRefContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#alias}.
	 * @param ctx the parse tree
	 */
	void enterAlias(OracleSQLParser.AliasContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#alias}.
	 * @param ctx the parse tree
	 */
	void exitAlias(OracleSQLParser.AliasContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#whereClause}.
	 * @param ctx the parse tree
	 */
	void enterWhereClause(OracleSQLParser.WhereClauseContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#whereClause}.
	 * @param ctx the parse tree
	 */
	void exitWhereClause(OracleSQLParser.WhereClauseContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#wherePredicate}.
	 * @param ctx the parse tree
	 */
	void enterWherePredicate(OracleSQLParser.WherePredicateContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#wherePredicate}.
	 * @param ctx the parse tree
	 */
	void exitWherePredicate(OracleSQLParser.WherePredicateContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#conditionExpr}.
	 * @param ctx the parse tree
	 */
	void enterConditionExpr(OracleSQLParser.ConditionExprContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#conditionExpr}.
	 * @param ctx the parse tree
	 */
	void exitConditionExpr(OracleSQLParser.ConditionExprContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#orderByList}.
	 * @param ctx the parse tree
	 */
	void enterOrderByList(OracleSQLParser.OrderByListContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#orderByList}.
	 * @param ctx the parse tree
	 */
	void exitOrderByList(OracleSQLParser.OrderByListContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#orderByItem}.
	 * @param ctx the parse tree
	 */
	void enterOrderByItem(OracleSQLParser.OrderByItemContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#orderByItem}.
	 * @param ctx the parse tree
	 */
	void exitOrderByItem(OracleSQLParser.OrderByItemContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#limitClause}.
	 * @param ctx the parse tree
	 */
	void enterLimitClause(OracleSQLParser.LimitClauseContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#limitClause}.
	 * @param ctx the parse tree
	 */
	void exitLimitClause(OracleSQLParser.LimitClauseContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#fetchClause}.
	 * @param ctx the parse tree
	 */
	void enterFetchClause(OracleSQLParser.FetchClauseContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#fetchClause}.
	 * @param ctx the parse tree
	 */
	void exitFetchClause(OracleSQLParser.FetchClauseContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#integer}.
	 * @param ctx the parse tree
	 */
	void enterInteger(OracleSQLParser.IntegerContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#integer}.
	 * @param ctx the parse tree
	 */
	void exitInteger(OracleSQLParser.IntegerContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#primary}.
	 * @param ctx the parse tree
	 */
	void enterPrimary(OracleSQLParser.PrimaryContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#primary}.
	 * @param ctx the parse tree
	 */
	void exitPrimary(OracleSQLParser.PrimaryContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#expr}.
	 * @param ctx the parse tree
	 */
	void enterExpr(OracleSQLParser.ExprContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#expr}.
	 * @param ctx the parse tree
	 */
	void exitExpr(OracleSQLParser.ExprContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#opExprSuffix}.
	 * @param ctx the parse tree
	 */
	void enterOpExprSuffix(OracleSQLParser.OpExprSuffixContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#opExprSuffix}.
	 * @param ctx the parse tree
	 */
	void exitOpExprSuffix(OracleSQLParser.OpExprSuffixContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#numberLiteral}.
	 * @param ctx the parse tree
	 */
	void enterNumberLiteral(OracleSQLParser.NumberLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#numberLiteral}.
	 * @param ctx the parse tree
	 */
	void exitNumberLiteral(OracleSQLParser.NumberLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#floatLiteral}.
	 * @param ctx the parse tree
	 */
	void enterFloatLiteral(OracleSQLParser.FloatLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#floatLiteral}.
	 * @param ctx the parse tree
	 */
	void exitFloatLiteral(OracleSQLParser.FloatLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#stringLiteral}.
	 * @param ctx the parse tree
	 */
	void enterStringLiteral(OracleSQLParser.StringLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#stringLiteral}.
	 * @param ctx the parse tree
	 */
	void exitStringLiteral(OracleSQLParser.StringLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#trueLiteral}.
	 * @param ctx the parse tree
	 */
	void enterTrueLiteral(OracleSQLParser.TrueLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#trueLiteral}.
	 * @param ctx the parse tree
	 */
	void exitTrueLiteral(OracleSQLParser.TrueLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#falseLiteral}.
	 * @param ctx the parse tree
	 */
	void enterFalseLiteral(OracleSQLParser.FalseLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#falseLiteral}.
	 * @param ctx the parse tree
	 */
	void exitFalseLiteral(OracleSQLParser.FalseLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#sysdateLiteral}.
	 * @param ctx the parse tree
	 */
	void enterSysdateLiteral(OracleSQLParser.SysdateLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#sysdateLiteral}.
	 * @param ctx the parse tree
	 */
	void exitSysdateLiteral(OracleSQLParser.SysdateLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#currentDateLiteral}.
	 * @param ctx the parse tree
	 */
	void enterCurrentDateLiteral(OracleSQLParser.CurrentDateLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#currentDateLiteral}.
	 * @param ctx the parse tree
	 */
	void exitCurrentDateLiteral(OracleSQLParser.CurrentDateLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#currentTimestampLiteral}.
	 * @param ctx the parse tree
	 */
	void enterCurrentTimestampLiteral(OracleSQLParser.CurrentTimestampLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#currentTimestampLiteral}.
	 * @param ctx the parse tree
	 */
	void exitCurrentTimestampLiteral(OracleSQLParser.CurrentTimestampLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#rownumLiteral}.
	 * @param ctx the parse tree
	 */
	void enterRownumLiteral(OracleSQLParser.RownumLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#rownumLiteral}.
	 * @param ctx the parse tree
	 */
	void exitRownumLiteral(OracleSQLParser.RownumLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#nullLiteral}.
	 * @param ctx the parse tree
	 */
	void enterNullLiteral(OracleSQLParser.NullLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#nullLiteral}.
	 * @param ctx the parse tree
	 */
	void exitNullLiteral(OracleSQLParser.NullLiteralContext ctx);
	/**
	 * Enter a parse tree produced by {@link OracleSQLParser#bindLiteral}.
	 * @param ctx the parse tree
	 */
	void enterBindLiteral(OracleSQLParser.BindLiteralContext ctx);
	/**
	 * Exit a parse tree produced by {@link OracleSQLParser#bindLiteral}.
	 * @param ctx the parse tree
	 */
	void exitBindLiteral(OracleSQLParser.BindLiteralContext ctx);
}