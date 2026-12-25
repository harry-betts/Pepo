use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::CommandSource;

pub use pepo_command::node::*;

pub mod attached {
    pub use pepo_command::node::attached::*;
    pub type AttachedNode =
        pepo_command::node::attached::AttachedNode<crate::command::CommandSource>;
    pub type RootAttachedNode =
        pepo_command::node::attached::RootAttachedNode<crate::command::CommandSource>;
    pub type LiteralAttachedNode =
        pepo_command::node::attached::LiteralAttachedNode<crate::command::CommandSource>;
    pub type CommandAttachedNode =
        pepo_command::node::attached::CommandAttachedNode<crate::command::CommandSource>;
    pub type ArgumentAttachedNode =
        pepo_command::node::attached::ArgumentAttachedNode<crate::command::CommandSource>;
}

pub mod detached {
    pub use pepo_command::node::detached::*;
    pub type DetachedNode =
        pepo_command::node::detached::DetachedNode<crate::command::CommandSource>;
    pub type LiteralDetachedNode =
        pepo_command::node::detached::LiteralDetachedNode<crate::command::CommandSource>;
    pub type CommandDetachedNode =
        pepo_command::node::detached::CommandDetachedNode<crate::command::CommandSource>;
    pub type ArgumentDetachedNode =
        pepo_command::node::detached::ArgumentDetachedNode<crate::command::CommandSource>;
}

pub mod tree {
    pub use pepo_command::node::tree::*;
    pub type Tree = pepo_command::node::tree::Tree<crate::command::CommandSource>;
}

pub mod dispatcher {
    pub use pepo_command::dispatcher::*;
    pub type CommandDispatcher =
        pepo_command::dispatcher::CommandDispatcher<crate::command::CommandSource>;
}

pub type Command = pepo_command::node::Command<CommandSource>;
pub type Requirement = pepo_command::node::Requirement<CommandSource>;
pub type Requirements = pepo_command::node::Requirements<CommandSource>;
pub type RedirectModifier = pepo_command::node::RedirectModifier<CommandSource>;
pub type RedirectModifierResult = pepo_command::node::RedirectModifierResult<CommandSource>;
pub type RedirectModifierExecutor = pepo_command::node::RedirectModifierExecutor<CommandSource>;

/// A struct implementing this trait is able to run with a given context.
pub trait CommandExecutor: Sync + Send {
    /// Executes this executor for a command.
    fn execute(&self, context: &CommandContext) -> pepo_command::node::CommandExecutorResult;
}

pub struct CommandExecutorAdapter<T>(pub T);

impl<T: CommandExecutor> pepo_command::node::CommandExecutor<CommandSource>
    for CommandExecutorAdapter<T>
{
    fn execute(
        &self,
        context: &pepo_command::context::command_context::CommandContext<'_, CommandSource>,
    ) -> pepo_command::node::CommandExecutorResult {
        self.0.execute(context)
    }
}

pub struct ArcCommandExecutorAdapter(pub std::sync::Arc<dyn CommandExecutor>);

impl pepo_command::node::CommandExecutor<CommandSource> for ArcCommandExecutorAdapter {
    fn execute(
        &self,
        context: &pepo_command::context::command_context::CommandContext<'_, CommandSource>,
    ) -> pepo_command::node::CommandExecutorResult {
        self.0.execute(context)
    }
}
